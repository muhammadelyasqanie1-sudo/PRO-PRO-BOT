//! Shared presentation helpers for user-facing chat cards.

pub const WIDE: &str = "━━━━━━━━━━━━━━━━━━";
pub const THIN: &str = "──────────────";

pub fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn header(icon: &str, title: &str, subtitle: Option<&str>) -> String {
    let mut lines = vec![format!("{icon}  <b>{}</b>", title.to_uppercase())];
    if let Some(sub) = subtitle {
        lines.push(format!("<i>{sub}</i>"));
    }
    lines.push(WIDE.to_string());
    lines.join("\n")
}

pub fn footer(note: Option<&str>) -> String {
    match note {
        Some(n) => format!("{WIDE}\n<i>{n}</i>"),
        None => WIDE.to_string(),
    }
}

pub fn keycap(index: usize) -> String {
    match index {
        1 => "1️⃣".into(),
        2 => "2️⃣".into(),
        3 => "3️⃣".into(),
        4 => "4️⃣".into(),
        5 => "5️⃣".into(),
        n => format!("{n}."),
    }
}

pub fn status_line(label: &str, value: &str) -> String {
    format!("{label}  <b>{value}</b>")
}

pub fn bar(percent: i64, width: usize) -> String {
    let percent = percent.clamp(0, 100) as f64;
    let filled = (percent * width as f64 / 100.0).round() as usize;
    "▰".repeat(filled) + &"▱".repeat(width.saturating_sub(filled))
}

pub fn quote(lines: &[&str]) -> String {
    format!("<blockquote>{}</blockquote>", lines.join("\n"))
}

pub fn spoiler_block(text: &str) -> String {
    format!("<blockquote expandable>{text}</blockquote>")
}

pub fn mask_number(number: &str) -> String {
    let chars: Vec<char> = number.chars().collect();
    if chars.len() <= 6 {
        return number.to_string();
    }
    let hidden = if chars.len() >= 9 { 4 } else { 3 };
    let visible = chars.len() - hidden;
    let tail_len = 4.min(visible.saturating_sub(2));
    let head_len = visible - tail_len;
    let head: String = chars[..head_len].iter().collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    format!("{head}{}{}", "•".repeat(hidden), tail)
}

pub fn number_prefix(number: &str) -> String {
    let d: String = number.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() > 6 {
        format!("{}XXX", &d[..6])
    } else if d.is_empty() {
        "—".into()
    } else {
        d
    }
}

pub fn country_flag(country: &str) -> String {
    let normalized = country.trim().to_lowercase();
    let base = normalized
        .split(" · ")
        .next()
        .unwrap_or("")
        .split(" - ")
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let flag = flag_for(&base).or_else(|| flag_for(&normalized));
    flag.unwrap_or("🌍").to_string()
}

fn flag_for(name: &str) -> Option<&'static str> {
    Some(match name {
        "afghanistan" => "🇦🇫",
        "united states" | "usa" | "us" => "🇺🇸",
        "united kingdom" | "uk" | "great britain" => "🇬🇧",
        "russia" | "russian federation" => "🇷🇺",
        "india" => "🇮🇳",
        "pakistan" => "🇵🇰",
        "bangladesh" => "🇧🇩",
        "indonesia" => "🇮🇩",
        "brazil" => "🇧🇷",
        "canada" => "🇨🇦",
        "germany" => "🇩🇪",
        "france" => "🇫🇷",
        "turkey" | "türkiye" => "🇹🇷",
        "iran" | "iran, islamic republic of" => "🇮🇷",
        "united arab emirates" | "uae" => "🇦🇪",
        "saudi arabia" => "🇸🇦",
        "nigeria" => "🇳🇬",
        "egypt" => "🇪🇬",
        "vietnam" => "🇻🇳",
        "thailand" => "🇹🇭",
        "philippines" => "🇵🇭",
        "malaysia" => "🇲🇾",
        "nepal" => "🇳🇵",
        "uzbekistan" => "🇺🇿",
        "kazakhstan" => "🇰🇿",
        "ukraine" => "🇺🇦",
        "spain" => "🇪🇸",
        "italy" => "🇮🇹",
        "mexico" => "🇲🇽",
        "south africa" => "🇿🇦",
        "china" => "🇨🇳",
        "japan" => "🇯🇵",
        "south korea" | "korea" => "🇰🇷",
        "australia" => "🇦🇺",
        "poland" => "🇵🇱",
        "netherlands" => "🇳🇱",
        "sweden" => "🇸🇪",
        "switzerland" => "🇨🇭",
        "argentina" => "🇦🇷",
        "guinea" => "🇬🇳",
        "guinea-bissau" | "guinea bissau" => "🇬🇼",
        "mali" => "🇲🇱",
        "ivory coast" | "côte d'ivoire" | "cote divoire" => "🇨🇮",
        "senegal" => "🇸🇳",
        "sudan" => "🇸🇩",
        "south sudan" => "🇸🇸",
        "togo" => "🇹🇬",
        "tunisia" => "🇹🇳",
        "tanzania" => "🇹🇿",
        "uganda" => "🇺🇬",
        "zambia" => "🇿🇲",
        "zimbabwe" => "🇿🇼",
        "liberia" => "🇱🇷",
        "libya" => "🇱🇾",
        "madagascar" => "🇲🇬",
        "maldives" => "🇲🇻",
        "malawi" => "🇲🇼",
        "burundi" => "🇧🇮",
        "benin" => "🇧🇯",
        "burkina faso" => "🇧🇫",
        "cameroon" => "🇨🇲",
        "chad" => "🇹🇩",
        "congo" => "🇨🇬",
        "djibouti" => "🇩🇯",
        "eritrea" => "🇪🇷",
        "eswatini" => "🇸🇿",
        "ethiopia" => "🇪🇹",
        "gabon" => "🇬🇦",
        "gambia" => "🇬🇲",
        "ghana" => "🇬🇭",
        "kenya" => "🇰🇪",
        "lesotho" => "🇱🇸",
        "mauritania" => "🇲🇷",
        "morocco" => "🇲🇦",
        "mozambique" => "🇲🇿",
        "namibia" => "🇳🇦",
        "niger" => "🇳🇪",
        "rwanda" => "🇷🇼",
        "somalia" => "🇸🇴",
        "tajikistan" => "🇹🇯",
        "turkmenistan" => "🇹🇲",
        "hong kong" => "🇭🇰",
        "iraq" => "🇮🇶",
        "ireland" => "🇮🇪",
        "iceland" => "🇮🇸",
        "denmark" => "🇩🇰",
        "finland" => "🇫🇮",
        "norway" => "🇳🇴",
        "portugal" => "🇵🇹",
        "belgium" => "🇧🇪",
        "austria" => "🇦🇹",
        "greece" => "🇬🇷",
        "czechia" => "🇨🇿",
        "romania" => "🇷🇴",
        "hungary" => "🇭🇺",
        "bulgaria" => "🇧🇬",
        "serbia" => "🇷🇸",
        "croatia" => "🇭🇷",
        "slovakia" => "🇸🇰",
        "slovenia" => "🇸🇮",
        "lithuania" => "🇱🇹",
        "latvia" => "🇱🇻",
        "estonia" => "🇪🇪",
        "belarus" => "🇧🇾",
        "moldova" => "🇲🇩",
        "georgia" => "🇬🇪",
        "armenia" => "🇦🇲",
        "azerbaijan" => "🇦🇿",
        "kyrgyzstan" => "🇰🇬",
        "mongolia" => "🇲🇳",
        "laos" => "🇱🇦",
        "cambodia" => "🇰🇭",
        "myanmar" => "🇲🇲",
        "sri lanka" => "🇱🇰",
        "qatar" => "🇶🇦",
        "kuwait" => "🇰🇼",
        "bahrain" => "🇧🇭",
        "oman" => "🇴🇲",
        "jordan" => "🇯🇴",
        "lebanon" => "🇱🇧",
        "israel" => "🇮🇱",
        "palestine" => "🇵🇸",
        "yemen" => "🇾🇪",
        "timor-leste" | "timor leste" => "🇹🇱",
        "papua new guinea" => "🇵🇬",
        "new zealand" => "🇳🇿",
        "algeria" => "🇩🇿",
        "angola" => "🇦🇴",
        "colombia" => "🇨🇴",
        "chile" => "🇨🇱",
        "peru" => "🇵🇪",
        "venezuela" => "🇻🇪",
        "ecuador" => "🇪🇨",
        "uruguay" => "🇺🇾",
        "paraguay" => "🇵🇾",
        "bolivia" => "🇧🇴",
        "costa rica" => "🇨🇷",
        "panama" => "🇵🇦",
        "cuba" => "🇨🇺",
        "dominican republic" => "🇩🇴",
        _ => return None,
    })
}
