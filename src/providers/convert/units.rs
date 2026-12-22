//! Factor-based unit conversion.

use super::number::{decimals, grouped, leading, scientific, short};
use super::{Answer, Kind, Reply, splits};
use Category::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Category {
    Length,
    Mass,
    Temperature,
    Volume,
    Area,
    Speed,
    Time,
    Data,
    Energy,
    Pressure,
    Power,
}

struct Unit {
    category: Category,
    symbol: &'static str,
    /// Size in the category's base unit. Unused for temperatures.
    factor: f64,
    /// Shown first when no target is given.
    partner: &'static str,
    aliases: &'static str,
}

const fn u(
    category: Category,
    symbol: &'static str,
    factor: f64,
    partner: &'static str,
    aliases: &'static str,
) -> Unit {
    Unit { category, symbol, factor, partner, aliases }
}

impl Category {
    /// Offered after the partner unit.
    fn common(self) -> &'static [&'static str] {
        match self {
            Length => &["m", "cm", "km", "in", "ft", "yd", "mi"],
            Mass => &["kg", "g", "lb", "oz", "st"],
            Temperature => &["°C", "°F", "K"],
            Volume => &["L", "mL", "US gal", "US cup", "US fl oz"],
            Area => &["m²", "ft²", "km²", "mi²", "ha", "acre"],
            Speed => &["km/h", "mph", "m/s", "kn"],
            Time => &["s", "min", "h", "day", "week", "year"],
            Data => &["B", "KB", "MB", "GB", "TB", "KiB", "MiB", "GiB"],
            Energy => &["J", "kJ", "kcal", "kWh", "BTU"],
            Pressure => &["kPa", "bar", "psi", "atm"],
            Power => &["W", "kW", "hp"],
        }
    }
    fn name(self) -> &'static str {
        match self {
            Length => "length",
            Mass => "mass",
            Temperature => "temperature",
            Volume => "volume",
            Area => "area",
            Speed => "speed",
            Time => "time",
            Data => "data",
            Energy => "energy",
            Pressure => "pressure",
            Power => "power",
        }
    }
}

#[rustfmt::skip]
const UNITS: &[Unit] = &[
    u(Length, "mm", 0.001, "in", "mm|millimeter|millimeters|millimetre|millimetres"),
    u(Length, "cm", 0.01, "in", "cm|centimeter|centimeters|centimetre|centimetres"),
    u(Length, "m", 1.0, "ft", "m|meter|meters|metre|metres"),
    u(Length, "km", 1000.0, "mi", "km|kilometer|kilometers|kilometre|kilometres|kms"),
    u(Length, "µm", 1e-06, "in", "um|µm|micron|microns|micrometer|micrometers"),
    u(Length, "in", 0.0254, "cm", "in|inch|inches|\"|″"),
    u(Length, "ft", 0.3048, "m", "ft|foot|feet|'|′"),
    u(Length, "yd", 0.9144, "m", "yd|yard|yards"),
    u(Length, "mi", 1609.344, "km", "mi|mile|miles"),
    u(Length, "nmi", 1852.0, "km", "nmi|nautical mile|nautical miles"),
    u(Mass, "mg", 1e-06, "oz", "mg|milligram|milligrams"),
    u(Mass, "g", 0.001, "oz", "g|gram|grams|gr"),
    u(Mass, "kg", 1.0, "lb", "kg|kilo|kilos|kilogram|kilograms|kgs"),
    u(Mass, "t", 1000.0, "US ton", "t|tonne|tonnes|metric ton|metric tons"),
    u(Mass, "oz", 0.028349523125, "g", "oz|ounce|ounces"),
    u(Mass, "lb", 0.45359237, "kg", "lb|lbs|pound|pounds"),
    u(Mass, "st", 6.35029318, "kg", "st|stone|stones"),
    u(Mass, "US ton", 907.18474, "t", "ton|tons|short ton|short tons|us ton"),
    u(Temperature, "°C", 1.0, "°F", "c|°c|celsius|centigrade|degc|deg c"),
    u(Temperature, "°F", 1.0, "°C", "f|°f|fahrenheit|degf|deg f"),
    u(Temperature, "K", 1.0, "°C", "k|kelvin"),
    u(Volume, "mL", 0.001, "US fl oz", "ml|milliliter|milliliters|millilitre|millilitres|cc|cm3|cm³"),
    u(Volume, "cL", 0.01, "US fl oz", "cl|centiliter|centilitre"),
    u(Volume, "dL", 0.1, "US cup", "dl|deciliter|decilitre"),
    u(Volume, "L", 1.0, "US gal", "l|liter|liters|litre|litres|ltr"),
    u(Volume, "m³", 1000.0, "ft³", "m3|m³|cubic meter|cubic meters|cubic metre|cubic metres"),
    u(Volume, "tsp", 0.00492892159375, "mL", "tsp|teaspoon|teaspoons"),
    u(Volume, "tbsp", 0.01478676478125, "mL", "tbsp|tablespoon|tablespoons"),
    u(Volume, "US fl oz", 0.0295735295625, "mL", "floz|fl oz|fluid ounce|fluid ounces|us fl oz"),
    u(Volume, "US cup", 0.2365882365, "mL", "cup|cups|us cup"),
    u(Volume, "US pt", 0.473176473, "L", "pt|pint|pints|us pint"),
    u(Volume, "US qt", 0.946352946, "L", "qt|quart|quarts"),
    u(Volume, "US gal", 3.785411784, "L", "gal|gallon|gallons|us gal|us gallon|us gallons"),
    u(Volume, "UK gal", 4.54609, "L", "uk gal|imperial gallon|imperial gallons|uk gallon|uk gallons"),
    u(Volume, "UK pt", 0.56826125, "mL", "uk pint|uk pints|imperial pint"),
    u(Volume, "ft³", 28.316846592, "m³", "ft3|ft³|cubic foot|cubic feet"),
    u(Area, "mm²", 1e-06, "in²", "mm2|mm²|sq mm"),
    u(Area, "cm²", 0.0001, "in²", "cm2|cm²|sq cm"),
    u(Area, "m²", 1.0, "ft²", "m2|m²|sq m|sqm|square meter|square meters|square metre|square metres"),
    u(Area, "km²", 1000000.0, "mi²", "km2|km²|sq km|square kilometer|square kilometers"),
    u(Area, "ha", 10000.0, "acre", "ha|hectare|hectares"),
    u(Area, "acre", 4046.8564224, "ha", "acre|acres|ac"),
    u(Area, "in²", 0.00064516, "cm²", "in2|in²|sq in|square inch|square inches"),
    u(Area, "ft²", 0.09290304, "m²", "ft2|ft²|sq ft|sqft|square foot|square feet"),
    u(Area, "yd²", 0.83612736, "m²", "yd2|yd²|sq yd|square yard|square yards"),
    u(Area, "mi²", 2589988.110336, "km²", "mi2|mi²|sq mi|square mile|square miles"),
    u(Speed, "m/s", 1.0, "km/h", "m/s|mps|meters per second|metres per second"),
    u(Speed, "km/h", 5.0 / 18.0, "mph", "km/h|kmh|kph|kmph|kilometers per hour|kilometres per hour"),
    u(Speed, "mph", 0.44704, "km/h", "mph|mi/h|miles per hour"),
    u(Speed, "kn", 463.0 / 900.0, "km/h", "kn|kt|kts|knot|knots"),
    u(Speed, "ft/s", 0.3048, "m/s", "ft/s|fps|feet per second"),
    u(Time, "ms", 0.001, "", "ms|millisecond|milliseconds"),
    u(Time, "s", 1.0, "", "s|sec|secs|second|seconds"),
    u(Time, "min", 60.0, "", "min|mins|minute|minutes"),
    u(Time, "h", 3600.0, "", "h|hr|hrs|hour|hours"),
    u(Time, "day", 86400.0, "", "d|day|days"),
    u(Time, "week", 604800.0, "", "wk|week|weeks"),
    u(Time, "month", 2629746.0, "", "mo|month|months"),
    u(Time, "year", 31556952.0, "", "y|yr|yrs|year|years"),
    u(Data, "bit", 0.125, "", "bit|bits"),
    u(Data, "B", 1.0, "", "b|byte|bytes"),
    u(Data, "KB", 1000.0, "", "kb|kilobyte|kilobytes"),
    u(Data, "MB", 1000000.0, "", "mb|megabyte|megabytes"),
    u(Data, "GB", 1000000000.0, "", "gb|gigabyte|gigabytes"),
    u(Data, "TB", 1000000000000.0, "", "tb|terabyte|terabytes"),
    u(Data, "KiB", 1024.0, "", "kib|kibibyte|kibibytes"),
    u(Data, "MiB", 1048576.0, "", "mib|mebibyte|mebibytes"),
    u(Data, "GiB", 1073741824.0, "", "gib|gibibyte|gibibytes"),
    u(Data, "TiB", 1099511627776.0, "", "tib|tebibyte|tebibytes"),
    u(Data, "Mbit", 125000.0, "", "mbit|megabit|megabits|mbps"),
    u(Data, "Gbit", 125000000.0, "", "gbit|gigabit|gigabits|gbps"),
    u(Energy, "J", 1.0, "cal", "j|joule|joules"),
    u(Energy, "kJ", 1000.0, "kcal", "kj|kilojoule|kilojoules"),
    u(Energy, "cal", 4.184, "J", "cal|calorie|calories"),
    u(Energy, "kcal", 4184.0, "kJ", "kcal|kilocalorie|kilocalories|food calories"),
    u(Energy, "Wh", 3600.0, "J", "wh|watt hour|watt hours"),
    u(Energy, "kWh", 3600000.0, "BTU", "kwh|kilowatt hour|kilowatt hours"),
    u(Energy, "BTU", 1055.05585262, "kWh", "btu|btus"),
    u(Pressure, "Pa", 1.0, "psi", "pa|pascal|pascals"),
    u(Pressure, "kPa", 1000.0, "psi", "kpa|kilopascal|kilopascals"),
    u(Pressure, "bar", 100000.0, "psi", "bar|bars"),
    u(Pressure, "psi", 6894.757293168, "bar", "psi"),
    u(Pressure, "atm", 101325.0, "bar", "atm|atmosphere|atmospheres"),
    u(Pressure, "mmHg", 133.322387415, "kPa", "mmhg|torr"),
    u(Power, "W", 1.0, "hp", "w|watt|watts"),
    u(Power, "kW", 1000.0, "hp", "kw|kilowatt|kilowatts"),
    u(Power, "MW", 1000000.0, "hp", "mw|megawatt|megawatts"),
    u(Power, "hp", 745.6998715822702, "kW", "hp|horsepower"),
];

fn find(text: &str) -> Option<&'static Unit> {
    let mut t = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    t = t.replace("degrees ", "").replace("degree ", "").replace("square ", "sq ");
    let by = |t: &str| UNITS.iter().find(|u| u.aliases.split('|').any(|a| a == t));
    by(&t).or_else(|| by(t.trim_end_matches('s')))
}

fn by_symbol(s: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.symbol == s)
}

fn scale(v: f64, from: &Unit, to: &Unit) -> f64 {
    if from.category != Temperature {
        return v * from.factor / to.factor;
    }
    let c = match from.symbol {
        "°F" => (v - 32.0) * 5.0 / 9.0,
        "K" => v - 273.15,
        _ => v,
    };
    match to.symbol {
        "°F" => c * 9.0 / 5.0 + 32.0,
        "K" => c + 273.15,
        _ => c,
    }
}

fn format(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && !(0.0001..1e15).contains(&a) {
        scientific(v, 4)
    } else if a >= 1000.0 {
        grouped(v, 2)
    } else {
        short(v, decimals(v, 6).min(6))
    }
}

fn amount(s: &str) -> Option<(f64, &'static Unit)> {
    let (v, unit) = match s.strip_prefix('-') {
        Some(rest) => leading(rest).map(|(v, u)| (-v, u))?,
        None => leading(s)?,
    };
    (!unit.is_empty()).then(|| find(unit)).flatten().map(|u| (v, u))
}

/// "<amount> <unit> to <unit>" with both units understood.
fn explicit(q: &str) -> Option<(f64, &'static Unit, &'static Unit)> {
    splits(q).into_iter().find_map(|(l, r)| {
        let (v, from) = amount(l)?;
        let to = find(r)?;
        (from.category == to.category).then_some((v, from, to))
    })
}

pub fn is_explicit(q: &str) -> bool {
    explicit(q).is_some()
}

pub fn convert(q: &str) -> Option<Reply> {
    let (v, from, targets, certain) = match explicit(q) {
        Some((v, from, to)) => (v, from, vec![to], true),
        None => {
            let (v, from) = amount(q)?;
            let mut t: Vec<&Unit> = by_symbol(from.partner).into_iter().collect();
            for s in from.category.common() {
                if let Some(u) = by_symbol(s)
                    && u.symbol != from.symbol
                    && t.iter().all(|x| x.symbol != u.symbol)
                {
                    t.push(u);
                }
            }
            (v, from, t, false)
        }
    };
    let input = format!("{} {}", format(v), from.symbol);
    let answers = targets
        .into_iter()
        .map(|to| {
            let n = format(scale(v, from, to));
            let out = format!("{n} {}", to.symbol);
            Answer::new(out.clone(), format!("{input} = {out}  ·  {}", from.category.name())).copying(n)
        })
        .collect();
    Some(Reply { kind: Kind::Unit, input, answers, certain })
}
