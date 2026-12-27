//! The time elsewhere: "time in london", "tokyo time", "5pm london in india".
//! The rules, daylight saving included, are those Windows keeps up to date; only the list of places is ours.
use crate::{Hit, Kind, ANSWER};
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    EnumDynamicTimeZoneInformation, FileTimeToSystemTime, GetDynamicTimeZoneInformation, SystemTimeToFileTime,
    SystemTimeToTzSpecificLocalTimeEx, TzSpecificLocalTimeToSystemTimeEx, DYNAMIC_TIME_ZONE_INFORMATION as Zone,
};

pub(crate) const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Windows zone (with an older one for a Windows that lacks it), then the places: "Name=other spelling=another".
/// A country is here only when all of it has one time; one with several is another spelling of its capital
/// when nearly everybody lives by that time, and is left out otherwise (United States, Russia, Brazil).
const PLACES: &[(&str, &str)] = &[
    ("GMT Standard Time", "London, Edinburgh, Manchester, Birmingham, Glasgow, Liverpool, Leeds, Belfast, Cardiff, Oxford, Cambridge, \
        the UK=united kingdom=great britain=britain, England, Scotland, Wales, Northern Ireland, Dublin, Ireland, Lisbon=portugal, Porto, \
        the Canary Islands=tenerife, the Faroe Islands, the Isle of Man"),
    ("Greenwich Standard Time", "Reykjavik, Iceland, Accra, Ghana, Dakar, Senegal, Abidjan, Ivory Coast=cote d'ivoire=c\u{f4}te d'ivoire, Bamako, Mali, \
        Ouagadougou, Burkina Faso, Togo, the Gambia, Guinea, Guinea-Bissau, Monrovia, Liberia, Freetown, Sierra Leone, Mauritania"),
    ("Sao Tome Standard Time", "Sao Tome and Principe=sao tome"),
    ("Morocco Standard Time", "Casablanca, Rabat, Marrakesh=marrakech, Morocco"),
    ("W. Europe Standard Time", "Berlin, Munich=m\u{fc}nchen, Hamburg, Frankfurt, Cologne=k\u{f6}ln, Stuttgart, Germany=deutschland, Amsterdam, Rotterdam, \
        the Hague, the Netherlands=holland, Rome, Milan, Naples, Florence, Venice, Turin, Italy, Vienna, Austria, Zurich=z\u{fc}rich, \
        Geneva, Bern, Basel, Switzerland, Stockholm, Gothenburg, Sweden, Oslo, Bergen, Norway, Luxembourg, Monaco, Malta, Valletta, \
        Liechtenstein, Andorra, San Marino, Vatican City=vatican"),
    ("Romance Standard Time", "Paris=france=cet, Lyon, Marseille, Nice, Madrid=spain, Barcelona, Seville, Valencia, Brussels, Antwerp, Belgium, \
        Copenhagen, Denmark"),
    ("Central Europe Standard Time", "Budapest, Hungary, Prague, the Czech Republic=czechia, Bratislava, Slovakia, Ljubljana, Slovenia, Belgrade, \
        Serbia, Tirana, Albania, Podgorica, Montenegro, Kosovo"),
    ("Central European Standard Time", "Warsaw, Krakow, Poland, Zagreb, Croatia, Sarajevo, Bosnia and Herzegovina=bosnia, Skopje, North Macedonia=macedonia"),
    ("W. Central Africa Standard Time", "Lagos, Abuja, Nigeria, Algiers, Algeria, Tunis, Tunisia, Luanda, Angola, Douala, Yaounde, Cameroon, Kinshasa, \
        Brazzaville, Libreville, Gabon, Benin, Niger, Chad, the Central African Republic, Equatorial Guinea"),
    ("GTB Standard Time", "Athens, Thessaloniki, Greece, Bucharest, Romania, Nicosia, Cyprus"),
    ("FLE Standard Time", "Helsinki, Finland, Kyiv=kiev, Ukraine, Riga, Latvia, Tallinn, Estonia, Vilnius, Lithuania, Sofia, Bulgaria"),
    ("E. Europe Standard Time", "Chisinau, Moldova"),
    ("Turkey Standard Time", "Istanbul, Ankara, Izmir, Antalya, Turkey=t\u{fc}rkiye=turkiye"),
    ("Israel Standard Time", "Jerusalem, Tel Aviv, Israel"),
    ("West Bank Standard Time", "Ramallah, Gaza, Palestine"),
    ("Middle East Standard Time", "Beirut, Lebanon"),
    ("Jordan Standard Time", "Amman, Jordan"),
    ("Syria Standard Time", "Damascus, Syria"),
    ("Egypt Standard Time", "Cairo, Alexandria, Egypt"),
    ("Libya Standard Time", "Tripoli, Libya"),
    ("Sudan Standard Time", "Khartoum, Sudan"),
    ("South Sudan Standard Time", "Juba, South Sudan"),
    ("South Africa Standard Time", "Johannesburg, Cape Town, Durban, Pretoria, South Africa, Harare, Zimbabwe, Lusaka, Zambia, Maputo, Mozambique, \
        Gaborone, Botswana, Kigali, Rwanda, Burundi, Lilongwe, Malawi, Lesotho, Eswatini=swaziland"),
    ("Namibia Standard Time", "Windhoek, Namibia"),
    ("Kaliningrad Standard Time", "Kaliningrad"),
    ("Arabic Standard Time", "Baghdad, Basra, Iraq"),
    ("Arab Standard Time", "Riyadh, Jeddah, Mecca=makkah, Medina, Dammam, Saudi Arabia=saudi=ksa, Kuwait City, Kuwait, Doha, Qatar, Manama, Bahrain, \
        Sanaa, Aden, Yemen"),
    ("Belarus Standard Time", "Minsk, Belarus"),
    ("Russian Standard Time", "Moscow, Saint Petersburg=st petersburg=st. petersburg"),
    ("E. Africa Standard Time", "Nairobi, Mombasa, Kenya, Addis Ababa, Ethiopia, Kampala, Uganda, Dar es Salaam, Zanzibar, Tanzania, Mogadishu, Somalia, \
        Djibouti, Eritrea, Antananarivo, Madagascar, the Comoros"),
    ("Iran Standard Time", "Tehran, Iran"),
    ("Arabian Standard Time", "Dubai, Abu Dhabi, Sharjah, the UAE=united arab emirates=emirates, Muscat, Oman"),
    ("Azerbaijan Standard Time", "Baku, Azerbaijan"),
    ("Georgian Standard Time", "Tbilisi=georgia"),
    ("Caucasus Standard Time", "Yerevan, Armenia"),
    ("Mauritius Standard Time", "Port Louis, Mauritius, Seychelles, Reunion=r\u{e9}union"),
    ("Afghanistan Standard Time", "Kabul, Afghanistan"),
    ("West Asia Standard Time", "Tashkent, Samarkand, Uzbekistan, Ashgabat, Turkmenistan, Dushanbe, Tajikistan, the Maldives"),
    ("Qyzylorda Standard Time", "Astana, Almaty, Kazakhstan"),
    ("Ekaterinburg Standard Time", "Yekaterinburg=ekaterinburg"),
    ("Pakistan Standard Time", "Karachi, Lahore, Islamabad, Rawalpindi, Pakistan"),
    ("India Standard Time", "Mumbai=bombay, Delhi=new delhi, Kolkata=calcutta, Chennai=madras, Bengaluru=bangalore, Hyderabad, Ahmedabad, Pune, Surat, \
        Rajkot, Vadodara=baroda, Jaipur, Lucknow, Kochi=cochin, Goa, India=ist"),
    ("Sri Lanka Standard Time", "Colombo, Sri Lanka"),
    ("Nepal Standard Time", "Kathmandu, Nepal"),
    ("Central Asia Standard Time", "Bishkek, Kyrgyzstan"),
    ("Bangladesh Standard Time", "Dhaka, Chittagong, Bangladesh, Thimphu, Bhutan"),
    ("Myanmar Standard Time", "Yangon=rangoon, Mandalay, Myanmar=burma"),
    ("SE Asia Standard Time", "Bangkok, Phuket, Thailand, Hanoi, Ho Chi Minh City=ho chi minh=saigon, Vietnam, Jakarta, Phnom Penh, Cambodia, Vientiane, Laos"),
    ("N. Central Asia Standard Time", "Novosibirsk"),
    ("North Asia Standard Time", "Krasnoyarsk"),
    ("North Asia East Standard Time", "Irkutsk"),
    ("China Standard Time", "Beijing=peking, Shanghai, Shenzhen, Guangzhou, Chengdu, Wuhan, Xi'an=xian, China, Hong Kong, Macau=macao"),
    ("Singapore Standard Time", "Singapore, Kuala Lumpur=kl, Penang, Malaysia, Manila, Cebu, the Philippines, Bali=denpasar, Brunei"),
    ("W. Australia Standard Time", "Perth"),
    ("Taipei Standard Time", "Taipei, Taiwan"),
    ("Ulaanbaatar Standard Time", "Ulaanbaatar=ulan bator"),
    ("Tokyo Standard Time", "Tokyo, Osaka, Kyoto, Nagoya, Sapporo, Fukuoka, Hiroshima, Japan, Palau, East Timor=timor-leste"),
    ("Korea Standard Time", "Seoul, Busan, Incheon, South Korea=korea"),
    ("North Korea Standard Time", "Pyongyang, North Korea"),
    ("Vladivostok Standard Time", "Vladivostok"),
    ("Cen. Australia Standard Time", "Adelaide"),
    ("AUS Central Standard Time", "Darwin"),
    ("E. Australia Standard Time", "Brisbane, the Gold Coast"),
    ("AUS Eastern Standard Time", "Sydney, Melbourne, Canberra"),
    ("Tasmania Standard Time", "Hobart"),
    ("West Pacific Standard Time", "Port Moresby, Guam"),
    ("Central Pacific Standard Time", "Honiara, the Solomon Islands, Noumea, New Caledonia, Port Vila, Vanuatu"),
    ("New Zealand Standard Time", "Auckland, Wellington=new zealand=nz, Christchurch"),
    ("Fiji Standard Time", "Suva, Fiji"),
    ("UTC+12", "Tuvalu, Nauru, the Marshall Islands"),
    ("Tonga Standard Time", "Tonga"),
    ("Samoa Standard Time", "Apia, Samoa"),
    ("UTC", "UTC=gmt"),
    ("Hawaiian Standard Time", "Honolulu, Hawaii"),
    ("Alaskan Standard Time", "Anchorage"),
    ("Pacific Standard Time", "Los Angeles=la=pst=pdt=pt, San Francisco=sf, San Diego, Seattle, Las Vegas=vegas, Sacramento, California"),
    ("British Columbia Standard Time|Pacific Standard Time", "Vancouver"),
    ("Pacific Standard Time (Mexico)", "Tijuana"),
    ("Alberta Standard Time|Mountain Standard Time", "Calgary, Edmonton"),
    ("US Mountain Standard Time", "Phoenix"),
    ("Mountain Standard Time", "Denver, Salt Lake City"),
    ("Central Standard Time", "Chicago, Houston, Dallas, Austin, San Antonio, New Orleans, Minneapolis, Nashville, Memphis, Kansas City, St. Louis=st louis"),
    ("Manitoba Standard Time|Central Standard Time", "Winnipeg"),
    ("Central Standard Time (Mexico)", "Mexico City, Guadalajara, Monterrey"),
    ("Eastern Standard Time (Mexico)", "Cancun=canc\u{fa}n"),
    ("Central America Standard Time", "Guatemala City, Guatemala, San Salvador, El Salvador, Tegucigalpa, Honduras, Managua, Nicaragua, Costa Rica, Belize"),
    ("Eastern Standard Time", "New York=nyc=new york city=est=edt=et, Washington=washington dc=dc, Boston, Miami, Atlanta, Philadelphia, Detroit, Orlando, \
        Charlotte, Toronto, Ottawa, Montreal=montr\u{e9}al, Quebec City, Nassau, the Bahamas"),
    ("SA Pacific Standard Time", "Bogota=bogot\u{e1}, Medellin=medell\u{ed}n, Colombia, Lima, Peru, Quito=ecuador, Panama City, Panama, Kingston, Jamaica"),
    ("Haiti Standard Time", "Port-au-Prince, Haiti"),
    ("Cuba Standard Time", "Havana, Cuba"),
    ("Atlantic Standard Time", "Halifax, Bermuda"),
    ("Newfoundland Standard Time", "St. John's=st john's=st johns"),
    ("Venezuela Standard Time", "Caracas, Venezuela"),
    ("SA Western Standard Time", "La Paz, Bolivia, San Juan, Puerto Rico, Santo Domingo, the Dominican Republic, Georgetown, Guyana, Barbados, \
        Port of Spain, Trinidad and Tobago=trinidad, Grenada, Dominica, Saint Lucia=st lucia, Antigua and Barbuda=antigua, Saint Kitts and Nevis, \
        Saint Vincent and the Grenadines, Manaus"),
    ("Pacific SA Standard Time", "Santiago=chile"),
    ("Paraguay Standard Time", "Asuncion=asunci\u{f3}n, Paraguay"),
    ("E. South America Standard Time", "S\u{e3}o Paulo=sao paulo, Rio de Janeiro=rio, Brasilia=bras\u{ed}lia"),
    ("Argentina Standard Time", "Buenos Aires, Argentina"),
    ("Montevideo Standard Time", "Montevideo, Uruguay"),
    ("SA Eastern Standard Time", "Paramaribo, Suriname"),
    ("Cape Verde Standard Time", "Praia, Cape Verde=cabo verde"),
    ("Greenland Standard Time", "Nuuk"),
    ("Azores Standard Time", "the Azores"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    name: &'static str,
    zone: &'static str,
}

/// By every spelling, lowercase, also without a leading "the".
static BY_NAME: LazyLock<HashMap<String, Place>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for (zone, places) in PLACES {
        for spellings in places.split(',').map(str::trim) {
            let name = spellings.split('=').next().unwrap_or(spellings);
            for s in spellings.split('=') {
                let s = s.to_lowercase();
                map.insert(s.strip_prefix("the ").unwrap_or(&s).to_string(), Place { name, zone });
            }
        }
    }
    map
});

/// Asked of Windows once: over a hundred reads of the registry.
static ZONES: LazyLock<HashMap<String, Zone>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for i in 0..1000 {
        let mut zone = Zone::default();
        // SAFETY: `zone` is ours and outlives the call.
        if unsafe { EnumDynamicTimeZoneInformation(i, &mut zone) } != 0 {
            break;
        }
        let key = &zone.TimeZoneKeyName;
        let end = key.iter().position(|c| *c == 0).unwrap_or(key.len());
        map.insert(String::from_utf16_lossy(&key[..end]), zone);
    }
    map
});

/// Fill the tables ahead of the first question.
pub(crate) fn warm_up() {
    LazyLock::force(&BY_NAME);
    LazyLock::force(&ZONES);
}

fn zone(names: &str) -> Option<&'static Zone> {
    names.split('|').find_map(|n| ZONES.get(n))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Where { Here, There(Place) }

impl Where {
    fn find(text: &str) -> Option<Where> {
        let text = text.trim();
        if matches!(text, "here" | "my time" | "local time") {
            return Some(Where::Here);
        }
        let text = text.strip_suffix(" time").unwrap_or(text);
        BY_NAME.get(text.strip_prefix("the ").unwrap_or(text)).copied().map(Where::There)
    }
    fn text(self) -> String {
        match self {
            Where::Here => "here".into(),
            Where::There(p) => format!("in {}", p.name),
        }
    }
    fn zone(self, here: &Zone) -> Option<&Zone> {
        match self {
            Where::Here => Some(here),
            Where::There(p) => zone(p.zone),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Ask {
    Now(Place),
    /// "5pm london in india"
    Clock { hour: u16, minute: u16, from: Where, to: Where },
}

fn parse(q: &str) -> Option<Ask> {
    if q.len() > 100 {
        return None;
    }
    let text = q.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_end_matches(['?', '=', ' ']);
    if let Some((hour, minute, rest)) = clock(text) {
        let (from, to) = if let Some(to) = rest.strip_prefix("to ") {
            (Where::Here, Where::find(to)?)
        } else {
            let rest = rest.strip_prefix("in ").or_else(|| rest.strip_prefix("at ")).unwrap_or(rest);
            match rest.split_once(" to ").or_else(|| rest.split_once(" in ")) {
                Some((from, to)) => (Where::find(from)?, Where::find(to)?),
                None => (Where::find(rest)?, Where::Here),
            }
        };
        return (from != to).then_some(Ask::Clock { hour, minute, from, to });
    }
    let text = ["what is the ", "what's the ", "whats the ", "current "].iter().find_map(|p| text.strip_prefix(p)).unwrap_or(text);
    let text = text.strip_suffix(" now").unwrap_or(text);
    let place = ["what time is it in ", "time in ", "time at ", "time "].iter().find_map(|p| text.strip_prefix(p)).or_else(|| text.strip_suffix(" time"))?;
    match Where::find(place)? {
        Where::There(p) => Some(Ask::Now(p)),
        Where::Here => None,
    }
}

/// "5pm london", "5:30 pm london", "17:00 london": hour, minute and the rest.
fn clock(text: &str) -> Option<(u16, u16, &str)> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let n = digits(text);
    let hour: u16 = text[..n].parse().ok().filter(|_| n <= 2)?;
    let mut rest = &text[n..];
    let mut minute = None;
    if let Some(after) = rest.strip_prefix([':', '.']) {
        minute = Some(after[..digits(after)].parse().ok().filter(|m| *m < 60 && digits(after) == 2)?);
        rest = &after[2..];
    }
    let with_colon = text[n..].starts_with(':');
    let half = rest.trim_start();
    let (hour, rest) = if let Some(after) = half.strip_prefix("am").filter(|_| (1..=12).contains(&hour)) {
        (hour % 12, after)
    } else if let Some(after) = half.strip_prefix("pm").filter(|_| (1..=12).contains(&hour)) {
        (hour % 12 + 12, after)
    } else {
        (Some(hour).filter(|h| *h < 24 && with_colon)?, rest)
    };
    Some((hour, minute.unwrap_or(0), rest.strip_prefix(' ')?))
}

/// Seconds between the start of 1601, where Windows counts from, and 1970.
const TO_1970: i64 = 11_644_473_600;

fn utc(unix: i64) -> Option<SYSTEMTIME> {
    let ticks = u64::try_from(unix.checked_add(TO_1970)?).ok()?.checked_mul(10_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    // SAFETY: both are ours and outlive the call.
    unsafe { FileTimeToSystemTime(&file, &mut time) }.ok()?;
    Some(time)
}

/// Seconds since 1970 of a date and time, read as if it were UTC.
fn unix(time: &SYSTEMTIME) -> Option<i64> {
    let mut file = FILETIME::default();
    // SAFETY: both are ours and outlive the call.
    unsafe { SystemTimeToFileTime(time, &mut file) }.ok()?;
    let ticks = (u64::from(file.dwHighDateTime) << 32) | u64::from(file.dwLowDateTime);
    Some((ticks / 10_000_000) as i64 - TO_1970)
}

fn local(zone: &Zone, unix: i64) -> Option<SYSTEMTIME> {
    let (from, mut to) = (utc(unix)?, SYSTEMTIME::default());
    // SAFETY: all three outlive the call.
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(zone), &from, &mut to) }.ok()?;
    Some(to)
}

/// "2026-12-22T14:05" as seconds since 1970, read as if it were UTC.
pub(crate) fn unix_from_iso(text: &str) -> Option<i64> {
    let (date, time) = text.split_once('T')?;
    let mut parts = date.split('-').chain(time.split(':')).map(|p| p.parse::<u16>().ok());
    let mut next = || parts.next().flatten();
    let time = SYSTEMTIME { wYear: next()?, wMonth: next()?, wDay: next()?, wHour: next()?, wMinute: next()?, ..Default::default() };
    unix(&time)
}

fn date(time: &SYSTEMTIME) -> Option<String> {
    let (weekday, month) = (WEEKDAYS.get(usize::from(time.wDayOfWeek))?, MONTHS.get(usize::from(time.wMonth).checked_sub(1)?)?);
    Some(format!("{weekday} {} {month}", time.wDay))
}

fn answer(ask: &Ask, now: i64, here: &Zone) -> Option<Hit> {
    let hhmm = |hour: u16, minute: u16| format!("{hour:02}:{minute:02}");
    let (time, place, subtitle) = match *ask {
        Ask::Now(place) => {
            let there = local(zone(place.zone)?, now)?;
            let minutes = (unix(&there)? - unix(&local(here, now)?)?) / 60;
            let gap = match (minutes.abs() / 60, minutes.abs() % 60) {
                (0, m) => format!("{m} min"),
                (h, 0) => format!("{h} h"),
                (h, m) => format!("{h} h {m} min"),
            };
            let compared = match minutes {
                0 => "same time as you".into(),
                m if m < 0 => format!("{gap} behind you"),
                _ => format!("{gap} ahead of you"),
            };
            (there, Where::There(place), format!("{}, {compared}", date(&there)?))
        }
        Ask::Clock { hour, minute, from, to } => {
            // That hour of today, as today is there.
            let there = SYSTEMTIME { wHour: hour, wMinute: minute, wSecond: 0, wMilliseconds: 0, ..local(from.zone(here)?, now)? };
            let mut moment = SYSTEMTIME::default();
            // SAFETY: all three outlive the call.
            unsafe { TzSpecificLocalTimeToSystemTimeEx(Some(from.zone(here)?), &there, &mut moment) }.ok()?;
            let time = local(to.zone(here)?, unix(&moment)?)?;
            (time, to, format!("{}, when it is {} {}", date(&time)?, hhmm(hour, minute), from.text()))
        }
    };
    let target = hhmm(time.wHour, time.wMinute);
    Some(Hit { kind: Kind::Time, title: format!("{target} {}", place.text()), subtitle, target, score: ANSWER, modified: None, size: None })
}

pub(crate) fn hit(q: &str) -> Option<Hit> {
    let ask = parse(q)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let mut here = Zone::default();
    // SAFETY: `here` is ours and outlives the call. Only u32::MAX means that it failed.
    if unsafe { GetDynamicTimeZoneInformation(&mut here) } == u32::MAX {
        return None;
    }
    answer(&ask, now, &here)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (title, subtitle, copied text) at a fixed moment (UTC), seen from India.
    fn at(moment: &str, q: &str) -> (String, String, String) {
        let ask = parse(q).unwrap_or_else(|| panic!("{q}: not understood"));
        let now = unix_from_iso(moment).expect("moment");
        let hit = answer(&ask, now, zone("India Standard Time").expect("India")).unwrap_or_else(|| panic!("{q}: no answer"));
        assert_eq!(hit.kind, Kind::Time);
        (hit.title, hit.subtitle, hit.target)
    }

    #[test]
    fn times_elsewhere() {
        for q in ["time in london", "london time", "Time  London", "what time is it in London?", "current time in london", "time in london now"] {
            let want = ("14:05 in London".to_string(), "Tuesday 22 December, 5 h 30 min behind you".to_string(), "14:05".to_string());
            assert_eq!(at("2026-12-22T14:05", q), want, "{q}");
        }
        for (q, title, subtitle) in [
            ("time tokyo", "23:05 in Tokyo", "Tuesday 22 December, 3 h 30 min ahead of you"),
            ("time in the uk", "14:05 in the UK", "Tuesday 22 December, 5 h 30 min behind you"),
            ("time in spain", "15:05 in Madrid", "Tuesday 22 December, 4 h 30 min behind you"),
            ("time in mumbai", "19:35 in Mumbai", "Tuesday 22 December, same time as you"),
            ("time in nepal", "19:50 in Nepal", "Tuesday 22 December, 15 min ahead of you"),
            ("sydney time", "01:05 in Sydney", "Wednesday 23 December, 5 h 30 min ahead of you"),
            ("time nyc", "09:05 in New York", "Tuesday 22 December, 10 h 30 min behind you"),
            ("time in dubai", "18:05 in Dubai", "Tuesday 22 December, 1 h 30 min behind you"),
            ("5pm london in india", "22:30 in India", "Tuesday 22 December, when it is 17:00 in London"),
            ("5:30 pm in london", "23:00 here", "Tuesday 22 December, when it is 17:30 in London"),
            ("9am to new york", "22:30 in New York", "Monday 21 December, when it is 09:00 here"),
            ("9pm est to ist", "07:30 in India", "Wednesday 23 December, when it is 21:00 in New York"),
            ("12am utc in tokyo", "09:00 in Tokyo", "Tuesday 22 December, when it is 00:00 in UTC"),
            ("18:45 paris time in tokyo", "02:45 in Tokyo", "Wednesday 23 December, when it is 18:45 in Paris"),
        ] {
            let got = at("2026-12-22T14:05", q);
            assert_eq!((got.0.as_str(), got.1.as_str()), (title, subtitle), "{q}");
        }
    }

    /// The hours around the changes of 2026, and over the end of the year.
    #[test]
    fn daylight_saving() {
        for (moment, q, title) in [
            ("2026-03-29T00:59", "time london", "00:59 in London"), ("2026-03-29T01:00", "time london", "02:00 in London"),
            ("2026-10-25T00:59", "time london", "01:59 in London"), ("2026-10-25T01:00", "time london", "01:00 in London"),
            ("2026-03-08T06:59", "time new york", "01:59 in New York"), ("2026-03-08T07:00", "time new york", "03:00 in New York"),
            ("2026-11-01T05:59", "time new york", "01:59 in New York"), ("2026-11-01T06:00", "time new york", "01:00 in New York"),
            ("2026-07-01T12:00", "time paris", "14:00 in Paris"), ("2026-07-01T12:00", "time phoenix", "05:00 in Phoenix"),
            ("2026-04-04T15:59", "time sydney", "02:59 in Sydney"), ("2026-04-04T16:00", "time sydney", "02:00 in Sydney"),
            ("2026-12-31T22:00", "time sydney", "09:00 in Sydney"), ("2026-12-31T12:30", "time auckland", "01:30 in Auckland"),
            ("2026-01-01T00:30", "time new york", "19:30 in New York"),
            // Between the American and the European change London is only four hours ahead of New York.
            ("2026-03-15T12:00", "5pm london to new york", "13:00 in New York"), ("2026-07-15T12:00", "5pm london in india", "21:30 in India"),
        ] {
            assert_eq!(at(moment, q).0, title, "{moment} {q}");
        }
    }

    #[test]
    fn every_place_has_a_zone_and_one_meaning() {
        let mut seen = std::collections::HashSet::new();
        for (names, places) in PLACES {
            // The newest zones may be missing on an older Windows: then their second name counts.
            assert!(zone(names).is_some(), "{names}");
            for s in places.split([',', '=']).map(|s| s.trim().to_lowercase()) {
                assert!(!s.is_empty() && seen.insert(s.clone()), "{s} is there twice");
            }
        }
        assert!(BY_NAME.len() > 350, "{}", BY_NAME.len());
    }

    #[test]
    fn other_text_is_left_alone() {
        for q in [
            "", "time", "time in", "time machine", "time in narnia", "london", "in london", "time in usa", "5 london", "5pm", "5pm in", "13pm london",
            "25:00 london", "5:7 london", "5.30 london", "5:60 london", "5pmlondon", "5pm london in london", "0am london", "time here", "5pm here", "\u{20b9}5pm london", "5:\u{20b9} london",
        ] {
            assert_eq!(parse(q), None, "{q}");
        }
        for bad in ["", "T", "2026-12-22", "2026-13-22T14:00", "a-b-cTd:e", "2026-12-22T14"] {
            assert_eq!(unix_from_iso(bad), None, "{bad}");
        }
    }
}
