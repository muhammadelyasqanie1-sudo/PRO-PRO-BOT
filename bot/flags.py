"""Country flags and service icons, matching the reference-bot style.

``🇲🇱 Mali (ML)`` style country buttons, ``🟢 WHATSAPP`` service buttons and
flagged OTP cards, like the bots the owner wants to imitate. Everything is
best-effort: unknown names fall back to a neutral emoji instead of breaking
a message.
"""
from __future__ import annotations

import re

_FALLBACK_FLAG = "🌍"
_FALLBACK_ICON = "📱"


def flag_from_code(code: str) -> str:
    """ISO-3166 alpha-2 ('ML') -> regional-indicator flag ('🇲🇱')."""
    code = (code or "").strip().upper()
    if len(code) != 2 or not code.isascii() or not code.isalpha():
        return ""
    return "".join(chr(0x1F1E6 + ord(ch) - 65) for ch in code)


# long aliases first is not needed: exact casefold lookup.
FLAG_BY_NAME: dict[str, str] = {
    # Afghanistan & region
    "afghanistan": "🇦🇫", "pakhtunistan": "🇦🇫",
    "pakistan": "🇵🇰", "bangladesh": "🇧🇩", "india": "🇮🇳",
    "sri lanka": "🇱🇰", "ceylon": "🇱🇰", "nepal": "🇳🇵",
    "bhutan": "🇧🇹", "maldives": "🇲🇻", "maldives islands": "🇲🇻",
    "iran": "🇮🇷", "iran, islamic republic of": "🇮🇷", "persia": "🇮🇷",
    # Middle East
    "iraq": "🇮🇶", "syria": "🇸🇾", "lebanon": "🇱🇧", "jordan": "🇯🇴",
    "israel": "🇮🇱", "palestine": "🇵🇸", "palestinian territory": "🇵🇸",
    "palestine, state of": "🇵🇸", "saudi arabia": "🇸🇦", "ksa": "🇸🇦",
    "kuwait": "🇰🇼", "bahrain": "🇧🇭", "qatar": "🇶🇦",
    "united arab emirates": "🇦🇪", "uae": "🇦🇪", "oman": "🇴🇲",
    "yemen": "🇾🇪", "turkey": "🇹🇷", "türkiye": "🇹🇷", "turkiye": "🇹🇷",
    "cyprus": "🇨🇾", "north cyprus": "🇨🇾",
    # Central Asia & Caucasus
    "kazakhstan": "🇰🇿", "uzbekistan": "🇺🇿", "turkmenistan": "🇹🇲",
    "kyrgyzstan": "🇰🇬", "tajikistan": "🇹🇯", "georgia": "🇬🇪",
    "armenia": "🇦🇲", "azerbaijan": "🇦🇿",
    # East Asia
    "china": "🇨🇳", "taiwan": "🇹🇼", "hong kong": "🇭🇰", "macau": "🇲🇴",
    "japan": "🇯🇵", "south korea": "🇰🇷", "korea": "🇰🇷",
    "republic of korea": "🇰🇷", "korea, south": "🇰🇷", "korea, republic of": "🇰🇷",
    "north korea": "🇰🇵", "dprk": "🇰🇵", "mongolia": "🇲🇳",
    # Southeast Asia
    "vietnam": "🇻🇳", "viet nam": "🇻🇳", "laos": "🇱🇦", "lao pdr": "🇱🇦",
    "cambodia": "🇰🇭", "thailand": "🇹🇭", "myanmar": "🇲🇲", "burma": "🇲🇲",
    "malaysia": "🇲🇾", "singapore": "🇸🇬", "indonesia": "🇮🇩",
    "brunei": "🇧🇳", "brunei darussalam": "🇧🇳", "philippines": "🇵🇭",
    "timor-leste": "🇹🇱", "timor leste": "🇹🇱", "east timor": "🇹🇱",
    # South Asia done above; Europe
    "russia": "🇷🇺", "russian federation": "🇷🇺", "ukraine": "🇺🇦",
    "belarus": "🇧🇾", "moldova": "🇲🇩", "romania": "🇷🇴", "bulgaria": "🇧🇬",
    "hungary": "🇭🇺", "poland": "🇵🇱", "czech republic": "🇨🇿", "czechia": "🇨🇿",
    "slovakia": "🇸🇰", "austria": "🇦🇹", "germany": "🇩🇪", "netherlands": "🇳🇱",
    "holland": "🇳🇱", "belgium": "🇧🇪", "luxembourg": "🇱🇺", "france": "🇫🇷",
    "monaco": "🇲🇨", "switzerland": "🇨🇭", "liechtenstein": "🇱🇮",
    "italy": "🇮🇹", "san marino": "🇸🇲", "vatican": "🇻🇦", "spain": "🇪🇸",
    "andorra": "🇦🇩", "portugal": "🇵🇹", "gibraltar": "🇬🇮",
    "united kingdom": "🇬🇧", "uk": "🇬🇧", "great britain": "🇬🇧",
    "britain": "🇬🇧", "england": "🇬🇧", "ireland": "🇮🇪", "iceland": "🇮🇸",
    "norway": "🇳🇴", "sweden": "🇸🇪", "denmark": "🇩🇰", "finland": "🇫🇮",
    "estonia": "🇪🇪", "latvia": "🇱🇻", "lithuania": "🇱🇹",
    "greece": "🇬🇷", "albania": "🇦🇱", "north macedonia": "🇲🇰",
    "macedonia": "🇲🇰", "serbia": "🇷🇸", "montenegro": "🇲🇪", "kosovo": "🇽🇰",
    "bosnia": "🇧🇦", "bosnia and herzegovina": "🇧🇦", "croatia": "🇭🇷",
    "slovenia": "🇸🇮", "malta": "🇲🇹",
    # Africa
    "morocco": "🇲🇦", "algeria": "🇩🇿", "tunisia": "🇹🇳", "libya": "🇱🇾",
    "egypt": "🇪🇬", "sudan": "🇸🇩", "south sudan": "🇸🇸", "ethiopia": "🇪🇹",
    "eritrea": "🇪🇷", "djibouti": "🇩🇯", "somalia": "🇸🇴", "kenya": "🇰🇪",
    "uganda": "🇺🇬", "tanzania": "🇹🇿", "rwanda": "🇷🇼", "burundi": "🇧🇮",
    "dr congo": "🇨🇩", "democratic republic of the congo": "🇨🇩",
    "congo-kinshasa": "🇨🇩", "congo": "🇨🇬",
    "republic of the congo": "🇨🇬", "congo-brazzaville": "🇨🇬",
    "gabon": "🇬🇦", "equatorial guinea": "🇬🇶", "cameroon": "🇨🇲",
    "nigeria": "🇳🇬", "benin": "🇧🇯", "togo": "🇹🇬", "ghana": "🇬🇭",
    "ivory coast": "🇨🇮", "côte d'ivoire": "🇨🇮", "cote d'ivoire": "🇨🇮",
    "cote divoire": "🇨🇮", "liberia": "🇱🇷", "sierra leone": "🇸🇱",
    "guinea": "🇬🇳", "guinea-bissau": "🇬🇼", "guinea bissau": "🇬🇼",
    "gambia": "🇬🇲", "senegal": "🇸🇳", "mali": "🇲🇱",
    "burkina faso": "🇧🇫", "niger": "🇳🇪", "chad": "🇹🇩",
    "central african republic": "🇨🇫", "cape verde": "🇨🇻", "cabo verde": "🇨🇻",
    "sao tome and principe": "🇸🇹", "mauritius": "🇲🇺", "seychelles": "🇸🇨",
    "comoros": "🇰🇲", "madagascar": "🇲🇬", "mozambique": "🇲🇿",
    "zimbabwe": "🇿🇼", "zambia": "🇿🇲", "malawi": "🇲🇼", "botswana": "🇧🇼",
    "namibia": "🇳🇦", "south africa": "🇿🇦", "lesotho": "🇱🇸",
    "eswatini": "🇸🇿", "swaziland": "🇸🇿", "angola": "🇦🇴",
    "mauritania": "🇲🇷",
    # Americas
    "united states": "🇺🇸", "usa": "🇺🇸", "us": "🇺🇸", "america": "🇺🇸",
    "united states of america": "🇺🇸", "canada": "🇨🇦", "mexico": "🇲🇽",
    "guatemala": "🇬🇹", "belize": "🇧🇿", "honduras": "🇭🇳",
    "el salvador": "🇸🇻", "nicaragua": "🇳🇮", "costa rica": "🇨🇷",
    "panama": "🇵🇦", "cuba": "🇨🇺", "jamaica": "🇯🇲", "haiti": "🇭🇹",
    "dominican republic": "🇩🇴", "puerto rico": "🇵🇷",
    "trinidad and tobago": "🇹🇹", "bahamas": "🇧🇸", "barbados": "🇧🇧",
    "brazil": "🇧🇷", "argentina": "🇦🇷", "chile": "🇨🇱", "peru": "🇵🇪",
    "bolivia": "🇧🇴", "paraguay": "🇵🇾", "uruguay": "🇺🇾",
    "colombia": "🇨🇴", "venezuela": "🇻🇪", "ecuador": "🇪🇨", "guyana": "🇬🇾",
    "suriname": "🇸🇷",
    # Oceania
    "australia": "🇦🇺", "new zealand": "🇳🇿", "fiji": "🇫🇯",
    "papua new guinea": "🇵🇬", "samoa": "🇼🇸", "tonga": "🇹🇴",
    "vanuatu": "🇻🇺", "solomon islands": "🇸🇧", "kiribati": "🇰🇮",
    # fallback labels used by some providers
    "any service": "🌐", "any country": "🌐", "other": "🌐",
    "unknown": "🌐",
}

_CODE_IN_PARENS = re.compile(r"\(([A-Za-z]{2})\)")
_SEPARATORS = re.compile(r"[·•\-–—|/,(]")


def _already_flagged(text: str) -> str:
    for ch in text:
        if 0x1F1E6 <= ord(ch) <= 0x1F1FF:
            return ch
    return ""


def flag_for(country: str) -> str:
    """Best-effort flag for a free-form country name like 'Afghanistan · Etisalat'."""
    text = (country or "").strip()
    if not text:
        return _FALLBACK_FLAG
    found = _already_flagged(text)
    if found:
        # a flag already present anywhere -> upgrade to the full pair if possible
        return text
    m = _CODE_IN_PARENS.search(text)
    if m:
        flag = flag_from_code(m.group(1))
        if flag:
            return flag
    base = _SEPARATORS.split(text)[0].strip().casefold()
    if not base:
        base = text.casefold()
    # the whole (cleaned) name first, so hyphenated names like "Timor-Leste" work
    full = re.sub(r"\s+", " ", text.casefold()).strip()
    flag = FLAG_BY_NAME.get(full)
    if flag:
        return flag
    flag = FLAG_BY_NAME.get(base)
    if flag:
        return flag
    # last resort: try each token (e.g. "United Kingdom (GB) - Three")
    for token in re.split(r"[\s]+", base):
        flag = FLAG_BY_NAME.get(token.strip())
        if flag:
            return flag
    flag = FLAG_BY_NAME.get(base.split()[0]) if base.split() else None
    if flag:
        return flag
    return _FALLBACK_FLAG


# Service icons, Nexus/KAMI reference style.
SERVICE_ICONS: list[tuple[str, str]] = [
    ("whatsapp", "🟢"),       # includes WhatsApp Business
    ("wa business", "🟢"),
    ("telegram", "✈️"),
    ("facebook", "🔵"),
    ("instagram", "📸"),
    ("tiktok", "🎵"),
    ("gmail", "✉️"),
    ("google", "🔎"),
    ("goffice", "🔎"),
    ("signal", "💬"),
    ("imo", "📞"),
    ("viber", "🟪"),
    ("line", "🟩"),
    ("wechat", "💚"),
    ("snapchat", "👻"),
    ("twitter", "🐦"),
    ("discord", "🎮"),
    ("steam", "🎮"),
    ("chatgpt", "🤖"),
    ("openai", "🤖"),
    ("microsoft", "🪟"),
    ("amazon", "📦"),
    ("ebay", "🛒"),
    ("uber", "🚗"),
    ("binance", "🟡"),
    ("twitch", "🟣"),
    ("linkedin", "🔷"),
    ("wechecker", "🧪"),
    ("we checker", "🧪"),
    ("wu checker", "🧪"),
    ("wuchecker", "🧪"),
]


def service_icon(service: str) -> str:
    """Best-effort icon for a service name ('whatsapp' -> '🟢')."""
    name = (service or "").strip().casefold()
    if not name:
        return _FALLBACK_ICON
    for needle, icon in SERVICE_ICONS:
        if needle in name:
            return icon
    return _FALLBACK_ICON


def decorate_service(service: str) -> str:
    return f"{service_icon(service)} {str(service or '').strip()}"


def iso_from_flag(flag: str) -> str:
    """Regional-indicator flag pair ('🇲🇱') -> ISO-3166 alpha-2 ('ML')."""
    if len(flag) == 2 and all(0x1F1E6 <= ord(ch) <= 0x1F1FF for ch in flag):
        return "".join(chr(ord(ch) - 0x1F1E6 + 65) for ch in flag)
    return ""


def decorate_country(country: str) -> str:
    """'Mali' -> '🇲🇱 Mali (ML)', the reference-bot button format.

    Keeps names that already carry a flag or an ISO code, and strips operator
    suffixes ('Afghanistan · Etisalat') without breaking hyphenated names
    ('Timor-Leste')."""
    text = str(country or "").strip()
    if not text:
        return f"{_FALLBACK_FLAG} Unknown"
    if _already_flagged(text):
        return text
    flag = flag_for(text)
    if flag == _FALLBACK_FLAG:
        return f"{flag} {text}"
    code = iso_from_flag(flag)
    if code and re.search(rf"\b{code}\b", text, re.IGNORECASE):
        # the name already shows its code (e.g. 'United Kingdom (GB)')
        return f"{flag} {text}"
    # display base: drop operator/annotation suffixes, keep hyphenated names
    base = re.split(r"[·•|/,]", text)[0].strip()
    base = re.split(r"\(", base)[0].strip() or text
    if not code:
        return f"{flag} {base}"
    return f"{flag} {base} ({code})"
