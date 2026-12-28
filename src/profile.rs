//! Профиль v1 читается один раз при запуске. Все пути внутри JSON задаёт схема.
use serde::de::{DeserializeSeed, Error as _, MapAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::OnceLock;

const LIMIT: usize = 16 * 1024;
const BUILTIN: &[u8] = include_bytes!("../profiles/lyutsik.json");

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    pub shape: Shape,
    pub coat: Coat,
    pub markings: Vec<Marking>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub length: f32,
    pub girth: f32,
    pub head: f32,
    pub ears: f32,
    pub tail: f32,
    pub fluff: f32,
    pub paws: f32,
    pub eyes: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coat {
    pub pattern: Pattern,
    pub base: [u8; 3],
    pub secondary: [u8; 3],
    pub light: [u8; 3],
    pub eyes: [u8; 3],
    pub inner_ear: [u8; 3],
    pub nose: [u8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Tabby,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marking {
    Chest,
    Blaze,
    FrontLeft,
    FrontRight,
    HindLeft,
    HindRight,
    TailTip,
}

// Обычный разбор в Value оставляет последнее значение повторного ключа.
// Проверяем ключи до вставки во всех трёх разрешённых объектах.
struct Object(&'static str);
type Fields = Map<String, Value>;

fn label(key: &str) -> String {
    let mut chars = key.escape_debug();
    let mut text: String = chars.by_ref().take(40).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    if text.is_empty() {
        text.push_str("\"\"");
    }
    text
}

impl<'de> DeserializeSeed<'de> for Object {
    type Value = Fields;
    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<Fields, D::Error> {
        de.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Object {
    type Value = Fields;
    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = if self.0.is_empty() {
            "Профиль"
        } else {
            self.0.trim_end_matches('.')
        };
        write!(out, "{path} — ожидается объект JSON")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut input: M) -> Result<Fields, M::Error> {
        let mut fields = Fields::new();
        while let Some(key) = input.next_key::<String>()? {
            if fields.contains_key(&key) {
                return Err(M::Error::custom(format!(
                    "{}{} — повтор поля",
                    self.0,
                    label(&key)
                )));
            }
            let value = match (self.0, key.as_str()) {
                ("", "coat") => Value::Object(input.next_value_seed(Object("coat."))?),
                ("", "shape") => Value::Object(input.next_value_seed(Object("shape."))?),
                _ => input.next_value::<Value>().map_err(|error| {
                    if error.to_string().starts_with("number out of range") {
                        M::Error::custom(format!(
                            "{}{} — слишком большое число",
                            self.0,
                            label(&key)
                        ))
                    } else {
                        error
                    }
                })?,
            };
            fields.insert(key, value);
        }
        Ok(fields)
    }
}

fn object(bytes: &[u8]) -> Result<Fields, String> {
    if bytes.len() > LIMIT {
        return Err("Размер файла превышает 16 КиБ".into());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|e| format!("Ожидается UTF-8, ошибка в байте {}", e.valid_up_to() + 1))?;
    let mut de = serde_json::Deserializer::from_str(text.strip_prefix('\u{feff}').unwrap_or(text));
    let mut root = Object("")
        .deserialize(&mut de)
        .and_then(|root| de.end().map(|_| root))
        .map_err(|error| {
            let location = format!("строка {}, столбец {}", error.line(), error.column());
            let text = error.to_string();
            let reason = if error.is_data() {
                let message = text
                    .rsplit_once(" at line ")
                    .map_or(text.as_str(), |(m, _)| m);
                if message.starts_with("invalid type: ") {
                    message
                        .rsplit_once(", expected ")
                        .map_or("Ожидается объект JSON", |(_, expected)| {
                            expected
                        })
                } else {
                    message
                }
            } else if error.is_eof() {
                "Файл оборван"
            } else if text.starts_with("number out of range") {
                "Слишком большое число"
            } else {
                "Ошибка синтаксиса JSON"
            };
            format!("{reason} ({location})")
        })?;
    if root.remove("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err("version — обязательно целое число 1".into());
    }
    Ok(root)
}

fn color(value: &Value) -> Result<[u8; 3], &'static str> {
    const BAD: &str = "ожидается цвет #RRGGBB без прозрачности";
    let digits = value
        .as_str()
        .and_then(|v| v.strip_prefix('#'))
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(BAD)?;
    let [_, r, g, b] = u32::from_str_radix(digits, 16)
        .map_err(|_| BAD)?
        .to_be_bytes();
    Ok([r, g, b])
}

fn markings(value: Value) -> Result<Vec<Marking>, String> {
    let items = value
        .as_array()
        .ok_or("markings — ожидается массив отметин")?;
    let mut result = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let marking = match item.as_str() {
            Some("chest") => Marking::Chest,
            Some("blaze") => Marking::Blaze,
            Some("front_left") => Marking::FrontLeft,
            Some("front_right") => Marking::FrontRight,
            Some("hind_left") => Marking::HindLeft,
            Some("hind_right") => Marking::HindRight,
            Some("tail_tip") => Marking::TailTip,
            _ => return Err(format!("markings[{i}] — неизвестная отметина")),
        };
        if result.contains(&marking) {
            return Err(format!("markings[{i}] — повтор отметины"));
        }
        result.push(marking);
    }
    Ok(result)
}

fn reject_unknown(fields: Fields, prefix: &str) -> Result<(), String> {
    if let Some(key) = fields.keys().next() {
        return Err(format!("{prefix}{} — неизвестное поле", label(key)));
    }
    Ok(())
}

// Наследуются только отсутствующие ключи. Явный null всегда остаётся ошибкой.
fn section(root: &mut Fields, key: &str) -> Fields {
    match root.remove(key) {
        Some(Value::Object(fields)) => fields,
        _ => Fields::new(), // Тип проверен в Object.
    }
}

impl Profile {
    fn decode(mut root: Fields, defaults: Option<&Profile>) -> Result<Self, String> {
        let name = match root.remove("name") {
            Some(Value::String(s))
                if (1..=32).contains(&s.chars().count())
                    && !s.trim().is_empty()
                    && !s.chars().any(char::is_control) =>
            {
                s
            }
            None => defaults.ok_or("name — отсутствует имя")?.name.clone(),
            _ => {
                return Err(
                    "name — нужно непустое имя из 1–32 символов без управляющих знаков".into(),
                )
            }
        };
        let markings = match root.remove("markings") {
            Some(v) => markings(v)?,
            None => defaults.map(|p| p.markings.clone()).unwrap_or_default(),
        };
        let mut coat = section(&mut root, "coat");
        let mut shape = section(&mut root, "shape");
        reject_unknown(root, "")?;

        let pattern = match coat.remove("pattern") {
            None => defaults.map(|p| p.coat.pattern),
            Some(v) => match v.as_str() {
                Some("tabby") => Some(Pattern::Tabby),
                Some("solid") => Some(Pattern::Solid),
                _ => None,
            },
        }
        .ok_or("coat.pattern — допустимы tabby или solid")?;
        let mut rgb = |key: &str, inherit: fn(Coat) -> [u8; 3]| {
            match coat.remove(key) {
                Some(value) => color(&value),
                None => defaults.map(|p| inherit(p.coat)).ok_or("не задан цвет"),
            }
            .map_err(|err| format!("coat.{key} — {err}"))
        };
        let palette = Coat {
            pattern,
            base: rgb("base", |c| c.base)?,
            secondary: rgb("secondary", |c| c.secondary)?,
            light: rgb("light", |c| c.light)?,
            eyes: rgb("eyes", |c| c.eyes)?,
            inner_ear: rgb("inner_ear", |c| c.inner_ear)?,
            nose: rgb("nose", |c| c.nose)?,
        };
        reject_unknown(coat, "coat.")?;

        let mut factor = |key: &str, min: f64, max: f64, inherit: fn(Shape) -> f32| {
            // Сужение до f32 до проверки округлило бы 1.150000001 до допустимой длины.
            let value = match shape.remove(key) {
                None => defaults.map(|p| inherit(p.shape)),
                Some(v) => v
                    .as_f64()
                    .filter(|x| (min..=max).contains(x))
                    .map(|x| x as f32),
            };
            value.ok_or_else(|| format!("shape.{key} — нужно число от {min} до {max} включительно"))
        };
        let proportions = Shape {
            length: factor("length", 0.70, 1.15, |s| s.length)?,
            girth: factor("girth", 0.65, 1.15, |s| s.girth)?,
            head: factor("head", 0.80, 1.25, |s| s.head)?,
            ears: factor("ears", 0.70, 1.35, |s| s.ears)?,
            tail: factor("tail", 0.65, 1.25, |s| s.tail)?,
            fluff: factor("fluff", 0.40, 1.20, |s| s.fluff)?,
            paws: factor("paws", 0.65, 1.20, |s| s.paws)?,
            eyes: factor("eyes", 0.80, 1.20, |s| s.eyes)?,
        };
        reject_unknown(shape, "shape.")?;
        Ok(Self {
            name,
            shape: proportions,
            coat: palette,
            markings,
        })
    }

    fn default_profile() -> &'static Self {
        static PROFILE: OnceLock<Profile> = OnceLock::new();
        PROFILE.get_or_init(|| {
            object(BUILTIN)
                .and_then(|root| Self::decode(root, None))
                .expect("Встроенный profiles/lyutsik.json должен быть полным профилем v1")
        })
    }

    pub fn builtin() -> Self {
        Self::default_profile().clone()
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        Self::decode(object(bytes)?, Some(Self::default_profile()))
    }

    fn read_file(file: File) -> Result<Self, String> {
        let mut bytes = Vec::new();
        file.take((LIMIT + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Ошибка чтения файла — {e}"))?;
        Self::parse(&bytes)
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let file =
            File::open(path).map_err(|e| format!("Не удалось открыть {} — {e}", path.display()))?;
        Self::read_file(file)
    }

    pub fn load_next_to(exe: &Path) -> (Self, Option<String>) {
        let result = match File::open(exe.with_file_name("cat.json")) {
            Ok(file) => Self::read_file(file),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::builtin(), None),
            Err(e) => Err(format!("Не удалось открыть файл — {e}")),
        };
        match result {
            Ok(profile) => (profile, None),
            Err(reason) => (Self::builtin(), Some(format!("cat.json — {reason}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FRIEND: &[u8] = include_bytes!("../profiles/friend.example.json");

    fn rejected(text: &str, path: &str) {
        let error = Profile::parse(text.as_bytes()).unwrap_err();
        assert!(
            error.contains(path),
            "для {text} ожидалось {path}, получено {error}"
        );
    }

    #[test]
    fn profiles_and_inheritance() {
        let cat = Profile::builtin();
        assert_eq!(Profile::parse(BUILTIN).unwrap(), cat);
        assert_eq!(Profile::parse(br#"{"version":1}"#).unwrap(), cat);
        assert_eq!(
            Profile::parse(br#"{"coat":{},"shape":{},"version":1}"#).unwrap(),
            cat
        );
        assert_eq!(cat.name, "Люцик");
        assert_eq!(cat.coat.pattern, Pattern::Tabby);
        assert_eq!(cat.coat.eyes, [255, 177, 36]);
        assert!(cat.markings.is_empty());
        let friend = Profile::parse(FRIEND).unwrap();
        assert_eq!(friend.name, "Персик");
        assert_eq!(friend.coat.pattern, Pattern::Solid);
        assert_eq!(friend.coat.base, [201, 116, 58]);
        assert_eq!(friend.coat.secondary, [141, 70, 39]);
        assert_eq!(friend.coat.eyes, [133, 172, 98]);
        assert_eq!(friend.coat.nose, cat.coat.nose);
        assert_eq!(friend.coat.inner_ear, cat.coat.inner_ear);
        assert_eq!(friend.shape.eyes, cat.shape.eyes);
        assert_eq!(friend.shape.length, 0.84);
        assert_eq!(friend.shape.paws, 0.78);
        assert_eq!(
            friend.markings,
            [
                Marking::Chest,
                Marking::FrontLeft,
                Marking::FrontRight,
                Marking::TailTip
            ]
        );
    }

    #[test]
    fn each_shape_limit_inclusive_before_f32_conversion() {
        for (field, low, high) in [
            ("length", 0.70, 1.15),
            ("girth", 0.65, 1.15),
            ("head", 0.80, 1.25),
            ("ears", 0.70, 1.35),
            ("tail", 0.65, 1.25),
            ("fluff", 0.40, 1.20),
            ("paws", 0.65, 1.20),
            ("eyes", 0.80, 1.20),
        ] {
            let input = |value: f64| format!(r#"{{"version":1,"shape":{{"{field}":{value}}}}}"#);
            for value in [low, high] {
                Profile::parse(input(value).as_bytes()).unwrap();
            }
            for value in [low - 1e-9, high + 1e-9] {
                rejected(&input(value), &format!("shape.{field}"));
            }
        }
        rejected(r#"{"version":1,"shape":{"head":1e999}}"#, "shape.head");
        rejected(r#"{"version":1,"shape":{"head":NaN}}"#, "строка");
    }

    #[test]
    fn rejects_wrong_types_duplicates_and_unknown_keys() {
        for (text, path) in [
            (r#"[]"#, "объект"),
            (r#"{}"#, "version"),
            (r#"{"version":2}"#, "version"),
            (r#"{"version":"1"}"#, "version"),
            (r#"{"version":true}"#, "version"),
            (r#"{"version":1,"version":1}"#, "version"),
            (r#"{"version":1,"file":"https://example.org"}"#, "file"),
            (r#"{"version":1,"coat":null}"#, "coat"),
            (r#"{"version":1,"shape":[]}"#, "shape"),
            (
                r##"{"version":1,"coat":{"base":"#112233","b\u0061se":"#ff7722"}}"##,
                "coat.base",
            ),
            (r#"{"version":1,"shape":{"eyes":1,"eyes":1}}"#, "shape.eyes"),
            (r#"{"version":1,"coat":{"stripe":1}}"#, "coat.stripe"),
            (r#"{"version":1,"shape":{"size":1}}"#, "shape.size"),
            (r#"{"version":1,"shape":{"tail":"1"}}"#, "shape.tail"),
            (r#"{"version":1,"shape":{"tail":"1+0"}}"#, "shape.tail"),
            (r#"{"version":1,"shape":{"paws":null}}"#, "shape.paws"),
            (
                r#"{"version":1,"coat":{"pattern":"Tabby"}}"#,
                "coat.pattern",
            ),
            (
                r#"{"version":1,"coat":{"pattern":{"solid":null}}}"#,
                "coat.pattern",
            ),
            (r#"{"version":1,"coat":{"base":0}}"#, "coat.base"),
            (r#"{"version":1,"coat":{"eyes":null}}"#, "coat.eyes"),
            (r#"{"version":1,"markings":null}"#, "markings"),
            (r#"{"version":1,"markings":[false]}"#, "markings[0]"),
            (
                r#"{"version":1,"markings":["blaze","blaze"]}"#,
                "markings[1]",
            ),
            (r#"{"version":1,"markings":["left"]}"#, "markings[0]"),
        ] {
            rejected(text, path);
        }
    }

    #[test]
    fn palette_and_all_markings() {
        let p = Profile::parse(br##"{"version":1,"coat":{"nose":"#00ffAA"},
            "markings":["chest","blaze","front_left","front_right","hind_left","hind_right","tail_tip"]}"##).unwrap();
        assert_eq!(p.coat.nose, [0, 255, 170]);
        assert_eq!(
            p.markings,
            [
                Marking::Chest,
                Marking::Blaze,
                Marking::FrontLeft,
                Marking::FrontRight,
                Marking::HindLeft,
                Marking::HindRight,
                Marking::TailTip
            ]
        );
        for bad in [
            "#ABC",
            "#FF00CC80",
            "FF1122",
            "#12+ABC",
            "#ююю",
            "#GG0011",
            "logo.png",
        ] {
            rejected(
                &format!(r#"{{"version":1,"coat":{{"nose":"{bad}"}}}}"#),
                "coat.nose",
            );
        }
    }

    #[test]
    fn unicode_names_use_scalar_count() {
        let input = |name: &str| serde_json::json!({"version":1, "name":name}).to_string();
        for s in ["Я".to_owned(), "🐈".repeat(32)] {
            assert_eq!(Profile::parse(input(&s).as_bytes()).unwrap().name, s);
        }
        for s in [
            "",
            "  \u{2003}",
            "a\nb",
            "\0",
            "a\u{7f}",
            "a\u{80}",
            "a\u{9f}",
            &"🐈".repeat(33),
        ] {
            rejected(&input(s), "name");
        }
        rejected(r#"{"version":1,"name":null}"#, "name");
    }

    #[test]
    fn syntax_encoding_and_size_include_bom() {
        let mut bytes = b"\xef\xbb\xbf{\"version\":1}".to_vec();
        bytes.resize(LIMIT, b' ');
        assert_eq!(Profile::parse(&bytes).unwrap(), Profile::builtin());
        bytes.push(b' ');
        assert!(Profile::parse(&bytes).unwrap_err().contains("16 КиБ"));
        assert!(Profile::parse(b"{\xff}").unwrap_err().contains("UTF-8"));
        rejected("{\n\"version\":1,}", "строка 2");
        rejected(r#"{"version":1} {}"#, "столбец");
        rejected(r#"{"version":1,"name":"\ud800"}"#, "строка");
        rejected("", "строка");
    }

    #[test]
    fn executable_directory_and_atomic_fallback() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("Люцик-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("Люцик.exe");
        let path = dir.join("cat.json");
        assert!(Profile::read(&path).is_err());
        assert_eq!(Profile::load_next_to(&exe), (Profile::builtin(), None));
        fs::write(&path, FRIEND).unwrap();
        assert_eq!(
            Profile::load_next_to(&exe),
            (Profile::parse(FRIEND).unwrap(), None)
        );
        let large = vec![b' '; LIMIT + 1];
        for bad in [
            br##"{"version":1,"name":"Other","coat":{"eyes":"#abcdef"},"shape":{"tail":10}}"##
                .as_slice(),
            br#"{"version":1,"name":"Other","markings":["blaze","blaze"]}"#,
            b"{",
            b"\xff",
            &large,
        ] {
            fs::write(&path, bad).unwrap();
            let (active, reason) = Profile::load_next_to(&exe);
            assert_eq!(active, Profile::builtin());
            assert!(reason.unwrap().contains(&Profile::read(&path).unwrap_err()));
            assert_eq!(fs::read(&path).unwrap(), bad);
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(Profile::load_next_to(&exe), (Profile::builtin(), None));
        fs::remove_dir(dir).unwrap();
    }
}
