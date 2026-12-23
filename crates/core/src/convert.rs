//! The launcher's conversions: "15 km in miles", "200 usd in ars" and "15 h in
//! Madrid". What was typed is understood here, in any of Kyse's languages; the
//! currency exchange and the time zones are provided by the app.

use crate::i18n::language;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Length,
    Mass,
    Volume,
    Area,
    Speed,
    Data,
    Temperature,
}

struct Unit {
    kind: Kind,
    symbol: &'static str,
    /// What it is worth in the base unit (temperatures are handled apart).
    factor: f64,
    /// Other ways of writing it, without accents and in lower case.
    names: &'static [&'static str],
}

const fn unit(kind: Kind, symbol: &'static str, factor: f64, names: &'static [&'static str]) -> Unit {
    Unit { kind, symbol, factor, names }
}

use Kind::*;

const UNITS: &[Unit] = &[
    unit(Length, "mm", 0.001, &["milimetro", "milimetros", "millimeter", "millimeters", "millimetre", "millimetres", "millimetro", "millimetri", "мм", "毫米", "ミリ"]),
    unit(Length, "cm", 0.01, &["centimetro", "centimetros", "centimeter", "centimeters", "centimetre", "centimetres", "zentimeter", "centimetri", "см", "厘米", "センチ"]),
    unit(Length, "m", 1.0, &["metro", "metros", "meter", "meters", "metre", "metres", "metri", "м", "米", "メートル"]),
    unit(Length, "km", 1000.0, &["kilometro", "kilometros", "quilometro", "quilometros", "kilometer", "kilometers", "kilometre", "kilometres", "chilometro", "chilometri", "км", "公里", "キロメートル"]),
    unit(Length, "in", 0.0254, &["\"", "pulgada", "pulgadas", "polegada", "polegadas", "inch", "inches", "pouce", "pouces", "zoll", "pollice", "pollici", "дюйм", "дюймов", "дюймы", "дюймах", "英寸", "インチ"]),
    unit(Length, "ft", 0.3048, &["pie", "pies", "pe", "pes", "foot", "feet", "pied", "pieds", "fuss", "fuß", "piede", "piedi", "фут", "футов", "футы", "футах", "英尺", "フィート"]),
    unit(Length, "yd", 0.9144, &["yarda", "yardas", "jarda", "jardas", "yard", "yards", "iarda", "iarde", "ярд", "ярдов", "码", "ヤード"]),
    unit(Length, "mi", 1609.344, &["milla", "millas", "milha", "milhas", "mile", "miles", "mille", "milles", "meile", "meilen", "miglio", "miglia", "миля", "миль", "мили", "милях", "英里", "マイル"]),
    unit(Mass, "mg", 1e-6, &["miligramo", "miligramos", "miligrama", "miligramas", "milligram", "milligrams", "мг", "毫克"]),
    unit(Mass, "g", 0.001, &["gr", "gramo", "gramos", "grama", "gramas", "gram", "grams", "gramme", "grammes", "gramm", "grammo", "grammi", "г", "克", "グラム"]),
    unit(Mass, "kg", 1.0, &["kilo", "kilos", "kilogramo", "kilogramos", "quilo", "quilos", "kilogram", "kilograms", "kilogramme", "kilogrammes", "kilogramm", "chilo", "chili", "кг", "公斤", "キログラム"]),
    unit(Mass, "t", 1000.0, &["tonelada", "toneladas", "ton", "tons", "tonne", "tonnes", "tonnen", "tonnellata", "tonnellate", "тонна", "тонн", "吨", "トン"]),
    unit(Mass, "oz", 0.028_349_523_125, &["onza", "onzas", "onca", "oncas", "ounce", "ounces", "once", "onces", "unze", "unzen", "oncia", "унция", "унций", "унциях", "盎司", "オンス"]),
    unit(Mass, "lb", 0.453_592_37, &["lbs", "libra", "libras", "pound", "pounds", "livre", "livres", "pfund", "libbra", "libbre", "фунт", "фунтов", "фунтах", "磅", "ポンド"]),
    unit(Volume, "ml", 0.001, &["cc", "mililitro", "mililitros", "milliliter", "milliliters", "millilitre", "millilitres", "мл", "毫升"]),
    unit(Volume, "cl", 0.01, &["centilitro", "centilitros", "centiliter", "centilitre", "centilitres"]),
    unit(Volume, "l", 1.0, &["lt", "litro", "litros", "liter", "liters", "litre", "litres", "litri", "л", "升", "リットル"]),
    unit(Volume, "gal", 3.785_411_784, &["galon", "galones", "galao", "galoes", "gallon", "gallons", "gallone", "gallonen", "galloni", "галлон", "галлонов", "加仑", "ガロン"]),
    unit(Volume, "fl oz", 0.029_573_529_562_5, &["floz", "onza liquida", "onzas liquidas", "fluid ounce", "fluid ounces"]),
    unit(Volume, "cup", 0.236_588_236_5, &["cups", "taza", "tazas", "xicara", "xicaras", "tasse", "tasses", "tassen", "tazza", "tazze", "杯", "カップ"]),
    unit(Volume, "tbsp", 0.014_786_764_781_25, &["cucharada", "cucharadas", "tablespoon", "tablespoons"]),
    unit(Volume, "tsp", 0.004_928_921_593_75, &["cucharadita", "cucharaditas", "teaspoon", "teaspoons"]),
    unit(Area, "m²", 1.0, &["m2", "metro cuadrado", "metros cuadrados", "square meters", "square metres", "平方米", "平米"]),
    unit(Area, "km²", 1e6, &["km2", "kilometros cuadrados", "square kilometers", "square kilometres"]),
    unit(Area, "ft²", 0.092_903_04, &["ft2", "sqft", "sq ft", "pies cuadrados", "square feet"]),
    unit(Area, "ha", 10_000.0, &["hectarea", "hectareas", "hectare", "hectares", "hektar", "ettaro", "ettari", "га", "公顷", "ヘクタール"]),
    unit(Area, "acre", 4_046.856_422_4, &["acres", "acri", "акр", "акров", "英亩", "エーカー"]),
    unit(Speed, "km/h", 1.0 / 3.6, &["kmh", "kph", "км/ч"]),
    unit(Speed, "mph", 0.447_04, &["mi/h", "millas por hora", "miles per hour"]),
    unit(Speed, "m/s", 1.0, &["м/с"]),
    unit(Speed, "kn", 0.514_444_444_444, &["nudo", "nudos", "knot", "knots", "noeud", "noeuds", "knoten", "nodo", "nodi"]),
    // The usual ones: 1 GB is a thousand MB; the ones Windows counts are GiB.
    unit(Data, "B", 1.0, &["byte", "bytes"]),
    unit(Data, "KB", 1e3, &["kilobyte", "kilobytes"]),
    unit(Data, "MB", 1e6, &["mega", "megas", "megabyte", "megabytes"]),
    unit(Data, "GB", 1e9, &["giga", "gigas", "gigabyte", "gigabytes"]),
    unit(Data, "TB", 1e12, &["tera", "teras", "terabyte", "terabytes"]),
    unit(Data, "KiB", 1024.0, &[]),
    unit(Data, "MiB", 1_048_576.0, &[]),
    unit(Data, "GiB", 1_073_741_824.0, &[]),
    unit(Data, "TiB", 1_099_511_627_776.0, &[]),
    unit(Temperature, "°C", 0.0, &["c", "ºc", "celsius", "centigrado", "centigrados", "grados", "цельсия", "摄氏度", "摂氏"]),
    unit(Temperature, "°F", 0.0, &["f", "ºf", "fahrenheit", "фаренгейта", "华氏度", "華氏"]),
    unit(Temperature, "K", 0.0, &["kelvin"]),
];

/// What goes between what you have and what you want.
const LINKS: &[&str] = &["en", "a", "in", "to", "em", "para", "nach", "zu", "в", "到", "→", "=", "->", "を", "は"];

fn find(name: &str) -> Option<&'static Unit> {
    let name = name.trim().trim_end_matches('.');
    UNITS.iter().find(|u| crate::fold(u.symbol) == name || u.names.contains(&name))
}

fn celsius(unit: &Unit, v: f64) -> f64 {
    match unit.symbol {
        "°F" => (v - 32.0) / 1.8,
        "K" => v - 273.15,
        _ => v,
    }
}

fn from_celsius(unit: &Unit, c: f64) -> f64 {
    match unit.symbol {
        "°F" => c * 1.8 + 32.0,
        "K" => c + 273.15,
        _ => c,
    }
}

/// The number at the start and what follows. A single comma or a single period
/// is the decimal one; with several, the earlier ones separate thousands.
fn leading_number(text: &str) -> Option<(f64, &str)> {
    let text = text.trim_start();
    let negative = text.starts_with('-');
    let body = text.strip_prefix('-').unwrap_or(text);
    let end = body.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(body.len());
    let raw = body[..end].trim_end_matches(['.', ',']);
    let last = raw.rfind(['.', ',']);
    let same = last.map_or(0, |i| raw.matches(&raw[i..=i]).count());
    // "1.500" is one thousand five hundred where the decimal mark is the comma (and
    // the other way round).
    let thousands = last.is_some_and(|i| {
        let sep = raw.as_bytes()[i] as char;
        let decimal = if language().decimal_comma() { ',' } else { '.' };
        same > 1 || (raw.len() - i == 4 && sep != decimal && !raw.starts_with('0'))
    });
    let mut plain = String::new();
    for (i, c) in raw.char_indices() {
        if c.is_ascii_digit() {
            plain.push(c);
        } else if Some(i) == last && !thousands {
            plain.push('.');
        }
    }
    let v: f64 = plain.parse().ok()?;
    Some((if negative { -v } else { v }, body[end..].trim_start()))
}

/// A short number, with the language's decimal mark and thousands.
pub fn pretty(v: f64) -> String {
    let abs = v.abs();
    let digits = if abs == 0.0 || abs >= 1000.0 {
        2
    } else if abs >= 1.0 {
        4 - (abs.log10().floor() as i32 + 1).min(2)
    } else {
        (3 - abs.log10().floor() as i32).min(10)
    } as usize;
    let text = format!("{abs:.digits$}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let part = part.trim_end_matches('0');
    let whole = whole.parse().map(crate::i18n::thousands).unwrap_or_else(|_| whole.to_string());
    let sign = if v < 0.0 && (whole != "0" || !part.is_empty()) { "-" } else { "" };
    if part.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}{}{part}", if language().decimal_comma() { ',' } else { '.' })
    }
}

/// "A in B": the two halves around the word that joins them.
fn halves(text: &str) -> Vec<(String, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    (1..words.len().saturating_sub(1))
        .filter(|&i| LINKS.contains(&words[i]))
        .map(|i| (words[..i].join(" "), words[i + 1..].join(" ")))
        .collect()
}

/// "15 km in miles" → ("15 km", "9.32 mi").
pub fn units(text: &str) -> Option<(String, String)> {
    let text = crate::fold(text);
    halves(&text).into_iter().find_map(|(from, to)| {
        let (v, name) = leading_number(&from)?;
        let (a, b) = (find(name)?, find(&to)?);
        if a.kind != b.kind || a.symbol == b.symbol {
            return None;
        }
        let out = if a.kind == Temperature { from_celsius(b, celsius(a, v)) } else { v * a.factor / b.factor };
        out.is_finite().then(|| (format!("{} {}", pretty(v), a.symbol), format!("{} {}", pretty(out), b.symbol)))
    })
}

/// An amount of money to convert to another currency (ISO codes).
#[derive(Debug, Clone, PartialEq)]
pub struct Money {
    pub amount: f64,
    pub from: String,
    pub to: String,
}

const CURRENCIES: &[(&str, &[&str])] = &[
    ("USD", &["$", "us$", "u$s", "dolar", "dolares", "dollar", "dollars", "dollari", "dollaro", "доллар", "долларов", "доллары", "долларах", "美元", "ドル"]),
    ("EUR", &["€", "euro", "euros", "евро", "欧元", "ユーロ"]),
    ("GBP", &["£", "libra esterlina", "libras esterlinas", "pound sterling", "英镑"]),
    ("BRL", &["r$", "real", "reales", "reais", "雷亚尔"]),
    ("JPY", &["yen", "yenes", "ienes", "йен", "日元", "円"]),
    ("CNY", &["yuan", "yuanes", "rmb", "юаней", "人民币", "元"]),
    ("RUB", &["₽", "rublo", "rublos", "ruble", "rubles", "рубль", "рублей", "рубли", "рублях", "卢布"]),
    ("CHF", &["franco suizo", "francos suizos", "swiss francs", "franken"]),
    ("UYU", &["pesos uruguayos"]),
    ("CLP", &["pesos chilenos"]),
    ("MXN", &["pesos mexicanos"]),
    ("COP", &["pesos colombianos"]),
    ("ARS", &["pesos argentinos"]),
];
/// The countries that call their currency peso.
const PESOS: &[&str] = &["ARS", "UYU", "CLP", "MXN", "COP", "DOP", "PHP", "CUP"];

/// `home`: the currency of the country set in Windows ("pesos" is its own).
fn currency(name: &str, home: &str) -> Option<String> {
    let name = name.trim();
    if matches!(name, "peso" | "pesos") {
        return PESOS.contains(&home).then(|| home.to_string());
    }
    if let Some((code, _)) = CURRENCIES.iter().find(|(_, names)| names.contains(&name)) {
        return Some(code.to_string());
    }
    (name.len() == 3 && name.chars().all(|c| c.is_ascii_lowercase())).then(|| name.to_uppercase())
}

/// "200 usd in ars", "50 euros in pesos". The codes may not exist: the exchange
/// table says so.
pub fn money(text: &str, home: &str) -> Option<Money> {
    let text = crate::fold(text);
    halves(&text).into_iter().find_map(|(from, to)| {
        let (amount, name) = match leading_number(&from) {
            Some(found) => found,
            // "$200", "€ 50".
            None => {
                let at = from.find(|c: char| c.is_ascii_digit())?;
                let (amount, rest) = leading_number(&from[at..])?;
                (rest.is_empty()).then_some((amount, from[..at].trim()))?
            }
        };
        let (from, to) = (currency(name, home)?, currency(&to, home)?);
        (from != to).then_some(Money { amount, from, to })
    })
}

/// What time it is (or will be) somewhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct Clock {
    /// The name, as shown.
    pub place: &'static str,
    /// The zone, with the name Windows gives it.
    pub zone: &'static str,
    /// A time there (minutes since midnight); without it, the current one.
    pub minutes: Option<u32>,
}

/// City and country, how they are written, and their zone in Windows.
pub const PLACES: &[(&str, &[&str], &str)] = &[
    (n!("Buenos Aires"), &["argentina", "布宜诺斯艾利斯"], "Argentina Standard Time"),
    (n!("Montevideo"), &["uruguay"], "Montevideo Standard Time"),
    (n!("Santiago"), &["chile", "santiago de chile"], "Pacific SA Standard Time"),
    (n!("São Paulo"), &["brasil", "brazil", "rio de janeiro", "brasilia"], "E. South America Standard Time"),
    (n!("Asunción"), &["paraguay"], "Paraguay Standard Time"),
    (n!("La Paz"), &["bolivia"], "SA Western Standard Time"),
    (n!("Lima"), &["peru"], "SA Pacific Standard Time"),
    (n!("Bogotá"), &["colombia"], "SA Pacific Standard Time"),
    (n!("Quito"), &["ecuador"], "SA Pacific Standard Time"),
    (n!("Caracas"), &["venezuela"], "Venezuela Standard Time"),
    (n!("Mexico City"), &["ciudad de mexico", "mexico", "cdmx", "mexico city"], "Central Standard Time (Mexico)"),
    (n!("New York"), &["nueva york", "new york", "nyc", "miami", "washington", "boston", "нью-йорк", "纽约", "ニューヨーク"], "Eastern Standard Time"),
    (n!("Toronto"), &[], "Eastern Standard Time"),
    (n!("Chicago"), &["dallas", "houston"], "Central Standard Time"),
    (n!("Denver"), &[], "Mountain Standard Time"),
    (n!("Los Angeles"), &["los angeles", "san francisco", "california", "seattle", "las vegas", "洛杉矶", "ロサンゼルス"], "Pacific Standard Time"),
    (n!("London"), &["londres", "london", "londra", "reino unido", "uk", "лондон", "伦敦", "ロンドン"], "GMT Standard Time"),
    (n!("Lisbon"), &["lisboa", "lisbon", "portugal"], "GMT Standard Time"),
    (n!("Madrid"), &["espana", "spain", "barcelona", "мадрид", "马德里", "マドリード"], "Romance Standard Time"),
    (n!("Paris"), &["paris", "francia", "france", "париж", "巴黎", "パリ"], "Romance Standard Time"),
    (n!("Rome"), &["roma", "rome", "italia", "italy", "milan", "milano", "рим", "罗马", "ローマ"], "W. Europe Standard Time"),
    (n!("Berlin"), &["berlin", "alemania", "germany", "deutschland", "munich", "берлин", "柏林", "ベルリン"], "W. Europe Standard Time"),
    (n!("Amsterdam"), &["amsterdam"], "W. Europe Standard Time"),
    (n!("Zurich"), &["zurich", "suiza", "switzerland"], "W. Europe Standard Time"),
    (n!("Athens"), &["atenas", "athens", "grecia", "greece"], "GTB Standard Time"),
    (n!("Kyiv"), &["kiev", "kyiv", "ucrania", "ukraine"], "FLE Standard Time"),
    (n!("Istanbul"), &["estambul", "istanbul", "turquia", "turkey"], "Turkey Standard Time"),
    (n!("Moscow"), &["moscu", "moscow", "moscou", "moskau", "mosca", "москва", "москве", "莫斯科", "モスクワ"], "Russian Standard Time"),
    (n!("Cairo"), &["el cairo", "cairo", "egipto", "egypt"], "Egypt Standard Time"),
    (n!("Tel Aviv"), &["jerusalen", "israel"], "Israel Standard Time"),
    (n!("Dubai"), &["dubai"], "Arabian Standard Time"),
    (n!("Delhi"), &["india", "nueva delhi", "mumbai", "bangalore"], "India Standard Time"),
    (n!("Bangkok"), &["tailandia", "thailand"], "SE Asia Standard Time"),
    (n!("Singapore"), &["singapur", "singapore"], "Singapore Standard Time"),
    (n!("Beijing"), &["pekin", "beijing", "peking", "pechino", "china", "shanghai", "пекин", "北京", "上海"], "China Standard Time"),
    (n!("Hong Kong"), &["香港"], "China Standard Time"),
    (n!("Seoul"), &["seul", "seoul", "corea", "korea", "首尔", "ソウル"], "Korea Standard Time"),
    (n!("Tokyo"), &["tokio", "tokyo", "toquio", "japon", "japan", "токио", "东京", "東京"], "Tokyo Standard Time"),
    (n!("Sydney"), &["sidney", "sydney", "australia", "сидней", "悉尼", "シドニー"], "AUS Eastern Standard Time"),
    (n!("Auckland"), &["nueva zelanda", "new zealand"], "New Zealand Standard Time"),
    ("UTC", &["gmt"], "UTC"),
];

/// "15:30", "15 h", "3 pm" at the start, and what follows. A number alone isn't
/// a time.
pub fn clock(text: &str) -> Option<(u32, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let hour: u32 = text[..end].parse().ok()?;
    let mut rest = &text[end..];
    let (mut minute, mut sure) = (0, false);
    if let Some(tail) = rest.strip_prefix([':', '：']) {
        let digits = tail.get(..2)?;
        minute = digits.parse().ok()?;
        rest = &tail[2..];
        sure = true;
    }
    let next = rest.trim_start();
    let suffix = |s: &str| next.strip_prefix(s).filter(|r| !r.starts_with(char::is_alphabetic));
    let mut hour = hour;
    if let Some(r) = suffix("pm").or_else(|| suffix("p.m.")) {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + 12;
        (rest, sure) = (r, true);
    } else if let Some(r) = suffix("am").or_else(|| suffix("a.m.")) {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour %= 12;
        (rest, sure) = (r, true);
    } else if let Some(r) = ["horas", "hs", "hrs", "uhr", "heures", "h"].into_iter().find_map(suffix) {
        (rest, sure) = (r, true);
    } else if let Some(r) = ["点", "時", "时"].into_iter().find_map(|s| next.strip_prefix(s)) {
        (rest, sure) = (r, true);
    }
    (sure && hour < 24 && minute < 60).then_some((hour * 60 + minute, rest))
}

/// "hora en Tokio", "time in Madrid", "15 h en Londres", "18:30 madrid".
pub fn place(text: &str) -> Option<Clock> {
    let text = crate::fold(text);
    let (minutes, rest) = match clock(&text) {
        Some((minutes, rest)) => (Some(minutes), rest),
        None => {
            let asked = ["que hora es", "hora", "what time is it", "time", "heure", "uhrzeit", "ora", "che ora e", "время", "时间", "時間"];
            // In Chinese and Japanese it goes after: "东京时间".
            let behind = ["时间", "の時間", "の時刻", "時間"];
            (None, asked.into_iter().find_map(|a| text.strip_prefix(a)).or_else(|| behind.into_iter().find_map(|a| text.strip_suffix(a)))?)
        }
    };
    let mut name = rest.trim().trim_end_matches(['?', '？']).trim();
    for link in ["en ", "in ", "em ", "a ", "в ", "de "] {
        name = name.strip_prefix(link).unwrap_or(name);
    }
    let (place, _, zone) = PLACES.iter().find(|(label, names, _)| crate::fold(label) == name || crate::fold(crate::i18n::tr(label)) == name || names.contains(&name))?;
    Some(Clock { place, zone, minutes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_in_several_languages() {
        let of = |t: &str| units(t).map(|(_, out)| out);
        assert_eq!(units("15 km in miles"), Some(("15 km".into(), "9.321 mi".into())));
        assert_eq!(of("100 km/h to mph").as_deref(), Some("62.14 mph"));
        assert_eq!(of("70 °F en °C").as_deref(), Some("21.11 °C"));
        assert_eq!(of("-40 c in f").as_deref(), Some("-40 °F"));
        assert_eq!(of("6 pies en cm").as_deref(), Some("182.88 cm"));
        assert_eq!(of("5 pfund in kg").as_deref(), Some("2.268 kg"));
        assert_eq!(of("1 TB en GiB").as_deref(), Some("931.32 GiB"));
        assert_eq!(of("2,5 kg em libras").as_deref(), Some("5.512 lb"));
        assert_eq!(of("1,500 m in km").as_deref(), Some("1.5 km"), "in English the comma separates thousands");
        assert_eq!(of("10 дюймов в см").as_deref(), Some("25.4 cm"));
        // Inches: "in" is the unit and also the word in the middle.
        assert_eq!(of("10 in in cm").as_deref(), Some("25.4 cm"));
        assert_eq!(of("15 km in kg"), None);
        assert_eq!(of("15 km in km"), None);
        assert_eq!(of("photos in km"), None);
        assert_eq!(of("15 km"), None);
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(pretty(1234567.891), "1,234,567.89");
        assert_eq!(pretty(0.000123), "0.000123");
        assert_eq!(pretty(-0.0), "0");
        assert_eq!(pretty(100.0), "100");
        assert_eq!(leading_number("1,234.5 km").unwrap().0, 1234.5);
        assert_eq!(leading_number("1.234.567").unwrap().0, 1234567.0);
        assert_eq!(leading_number("0.125 l").unwrap().0, 0.125);
        assert!(leading_number("km").is_none());
    }

    #[test]
    fn money_knows_names_and_codes() {
        let m = |t: &str, home: &str| money(t, home).map(|m| (m.amount, m.from, m.to));
        let is = |a: f64, f: &str, t: &str| Some((a, f.to_string(), t.to_string()));
        assert_eq!(m("200 usd en ars", ""), is(200.0, "USD", "ARS"));
        assert_eq!(m("50 euros en pesos", "ARS"), is(50.0, "EUR", "ARS"));
        assert_eq!(m("50 euros en pesos", "EUR"), None, "which pesos?");
        assert_eq!(m("$200 to eur", "USD"), is(200.0, "USD", "EUR"));
        assert_eq!(m("100 reais em dólares", "BRL"), is(100.0, "BRL", "USD"));
        assert_eq!(m("20 usd in usd", ""), None);
        assert_eq!(m("20 cats in bed", ""), None);
    }

    #[test]
    fn times_elsewhere() {
        let p = |t: &str| place(t).map(|c| (c.place, c.minutes));
        assert_eq!(p("hora en Tokio"), Some(("Tokyo", None)));
        assert_eq!(p("time in new york"), Some(("New York", None)));
        assert_eq!(p("东京时间"), Some(("Tokyo", None)));
        assert_eq!(p("uhrzeit in tokio"), Some(("Tokyo", None)));
        assert_eq!(p("heure à Tokyo"), Some(("Tokyo", None)));
        assert_eq!(p("время в Токио"), Some(("Tokyo", None)));
        assert_eq!(p("15 h Madrid"), Some(("Madrid", Some(900))));
        assert_eq!(p("9:30 en Londres"), Some(("London", Some(570))));
        assert_eq!(p("3 pm in paris"), Some(("Paris", Some(900))));
        assert_eq!(p("12 am utc"), Some(("UTC", Some(0))));
        assert_eq!(p("15 madrid"), None, "a number alone isn't a time");
        assert_eq!(p("25:00 madrid"), None);
        assert_eq!(p("hora de comer"), None);
        assert_eq!(p("9:5é madrid"), None);
    }
}
