// iCalendar (RFC 5545) for the widget Up Next: the text of a calendar goes in, the appointments between two moments come out.
// No page and no clock in here. "Wall" is what a clock on the wall shows, kept as the ms it would be in UTC: rules count in it, so that
// nine o'clock stays nine o'clock when the time changes. Only what lies near the asked days is turned into real moments.
const MIN = 60_000, DAY = 864e5, STEPS = 5000, FAR = Date.UTC(2100, 0) / DAY, LONGEST = 500, YEARS = 100 * 366;
/** So many steps all rules of a file together may take to find their last day. A large calendar needs a tenth of it. */
const COUNTED = 200_000;

// ---------- zones ----------
/** The names Windows and Outlook use, without "Standard Time" behind them. */
const WINDOWS = new Map(`dateline=Etc/GMT+12;utc-11=Etc/GMT+11;aleutian=America/Adak;hawaiian=Pacific/Honolulu;marquesas=Pacific/Marquesas;alaskan=America/Anchorage;utc-09=Etc/GMT+9;pacific standard time (mexico)=America/Tijuana
utc-08=Etc/GMT+8;pacific=America/Los_Angeles;us mountain=America/Phoenix;mountain standard time (mexico)=America/Mazatlan;mountain=America/Denver;yukon=America/Whitehorse;central america=America/Guatemala
central=America/Chicago;easter island=Pacific/Easter;central standard time (mexico)=America/Mexico_City;canada central=America/Regina;sa pacific=America/Bogota;eastern standard time (mexico)=America/Cancun
eastern=America/New_York;haiti=America/Port-au-Prince;cuba=America/Havana;us eastern=America/Indianapolis;turks and caicos=America/Grand_Turk;atlantic=America/Halifax;venezuela=America/Caracas
central brazilian=America/Cuiaba;sa western=America/La_Paz;pacific sa=America/Santiago;newfoundland=America/St_Johns;tocantins=America/Araguaina;paraguay=America/Asuncion;e. south america=America/Sao_Paulo
sa eastern=America/Cayenne;argentina=America/Buenos_Aires;montevideo=America/Montevideo;magallanes=America/Punta_Arenas;saint pierre=America/Miquelon;bahia=America/Bahia;utc-02=Etc/GMT+2
greenland=America/Godthab;azores=Atlantic/Azores;cape verde=Atlantic/Cape_Verde;utc=Etc/UTC;morocco=Africa/Casablanca;gmt=Europe/London;greenwich=Atlantic/Reykjavik;sao tome=Africa/Sao_Tome
w. europe=Europe/Berlin;central europe=Europe/Budapest;romance=Europe/Paris;central european=Europe/Warsaw;w. central africa=Africa/Lagos;gtb=Europe/Bucharest;middle east=Asia/Beirut;egypt=Africa/Cairo
e. europe=Europe/Chisinau;west bank=Asia/Hebron;south africa=Africa/Johannesburg;fle=Europe/Kiev;israel=Asia/Jerusalem;south sudan=Africa/Juba;kaliningrad=Europe/Kaliningrad;sudan=Africa/Khartoum
libya=Africa/Tripoli;namibia=Africa/Windhoek;jordan=Asia/Amman;arabic=Asia/Baghdad;syria=Asia/Damascus;turkey=Europe/Istanbul;arab=Asia/Riyadh;belarus=Europe/Minsk;russian=Europe/Moscow;e. africa=Africa/Nairobi
volgograd=Europe/Volgograd;iran=Asia/Tehran;arabian=Asia/Dubai;astrakhan=Europe/Astrakhan;azerbaijan=Asia/Baku;russia time zone 3=Europe/Samara;mauritius=Indian/Mauritius;saratov=Europe/Saratov
georgian=Asia/Tbilisi;caucasus=Asia/Yerevan;afghanistan=Asia/Kabul;west asia=Asia/Tashkent;qyzylorda=Asia/Qyzylorda;ekaterinburg=Asia/Yekaterinburg;pakistan=Asia/Karachi;india=Asia/Calcutta
sri lanka=Asia/Colombo;nepal=Asia/Katmandu;central asia=Asia/Bishkek;bangladesh=Asia/Dhaka;omsk=Asia/Omsk;myanmar=Asia/Rangoon;se asia=Asia/Bangkok;altai=Asia/Barnaul;w. mongolia=Asia/Hovd
north asia=Asia/Krasnoyarsk;n. central asia=Asia/Novosibirsk;tomsk=Asia/Tomsk;china=Asia/Shanghai;north asia east=Asia/Irkutsk;singapore=Asia/Singapore;w. australia=Australia/Perth;taipei=Asia/Taipei
ulaanbaatar=Asia/Ulaanbaatar;aus central w.=Australia/Eucla;transbaikal=Asia/Chita;tokyo=Asia/Tokyo;north korea=Asia/Pyongyang;korea=Asia/Seoul;yakutsk=Asia/Yakutsk;cen. australia=Australia/Adelaide
aus central=Australia/Darwin;e. australia=Australia/Brisbane;aus eastern=Australia/Sydney;west pacific=Pacific/Port_Moresby;tasmania=Australia/Hobart;vladivostok=Asia/Vladivostok;lord howe=Australia/Lord_Howe
bougainville=Pacific/Bougainville;russia time zone 10=Asia/Srednekolymsk;magadan=Asia/Magadan;norfolk=Pacific/Norfolk;sakhalin=Asia/Sakhalin;central pacific=Pacific/Guadalcanal;russia time zone 11=Asia/Kamchatka
new zealand=Pacific/Auckland;utc+12=Etc/GMT-12;fiji=Pacific/Fiji;chatham islands=Pacific/Chatham;utc+13=Etc/GMT-13;tonga=Pacific/Tongatapu;samoa=Pacific/Apia;line islands=Pacific/Kiritimati
kamchatka=Asia/Kamchatka;mid-atlantic=Etc/GMT+2;british columbia=America/Vancouver;alberta=America/Edmonton;manitoba=America/Winnipeg;coordinated universal time=UTC;greenwich mean time=Europe/London`.split(/[;\n]/).map((l) => l.split("=")));

const UTC = { ms: (w) => w };
/** Dates, times without a zone, and zones nobody knows. */
const LOCAL = { ms(w) { const d = new Date(w); return new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds()).getTime(); } };
function zoned(id) {
  const f = new Intl.DateTimeFormat("en-US", { timeZone: id, timeZoneName: "longOffset" }), days = new Map();
  const exact = (t) => { const m = /GMT(?:([+\-\u2212])(\d\d):(\d\d)(?::(\d\d))?)?$/.exec(f.format(t)); return m?.[1] ? (m[1] === "+" ? 1000 : -1000) * (m[2] * 3600 + m[3] * 60 + +(m[4] ?? 0)) : 0; };
  // Intl is slow: it is asked at the turn of a day, and within one only when the time changes on it.
  const turn = (d) => { let o = days.get(d); if (o === undefined) days.set(d, o = exact(d * DAY)); return o; };
  const off = (t) => { const d = Math.floor(t / DAY), a = turn(d); return a === turn(d + 1) ? a : exact(t); };
  return { ms(w) {
    const a = off(w - DAY), b = off(w + DAY); if (a === b || off(w - a) === a) return w - a;   // an hour that comes twice: the first one
    return off(w - b) === b ? w - b : w - a;   // an hour that is left out counts as before the change
  } };
}
const zones = new Map(), bareOf = (name) => name.replace(/^["\s/]+|["\s]+$/g, "");
/** Null: nobody knows it. Then the file itself may say what it means, see told(). */
function zoneOf(name) {
  let z = zones.get(name); if (z !== undefined) return z;
  const bare = bareOf(name), parts = bare.split("/"), last = (n) => parts.slice(-n).join("/"); z = null;
  // Some programs put their own name in front: /example.org/20260101_1/Europe/Berlin
  for (const id of [WINDOWS.get(last(1).toLowerCase().replace(/ standard time$/, "")), bare, last(3), last(2), last(1)]) if (id) try { z = zoned(id); break; } catch { /* not this one */ }
  zones.set(name, z); return z;
}

/** A zone as a file describes it: each part of it begins at a moment on the wall, once or by a rule, and says how far the wall is from UTC from then on. */
function told(parts) {
  const years = new Map(), early = parts.reduce((a, b) => b.start.w < a.start.w ? b : a);
  /** All changes that matter for one year, in their order. */
  const turns = (y) => {
    let l = years.get(y); if (l) return l; l = []; const a = Date.UTC(y - 1, 0), b = Date.UTC(y + 1, 0);
    for (const p of parts) {
      const add = (w) => { if (w < b) l.push({ w, from: p.from, to: p.to }); }; add(p.start.w); for (const x of p.plus ?? []) add(x.w);
      if (p.rule) walk(p, p.periods ??= periods(p), a, Math.min(b, p.rule.until ? p.rule.until.w + DAY : Infinity), (w) => { add(w); });
    }
    years.set(y, l.sort((a, b) => a.w - b.w)); return l;
  };
  return { ms(w) {
    let off = early.from, d; for (const t of turns(new Date(w).getUTCFullYear())) { if (t.w > w) break; off = (d = t.to - t.from) > 0 && w < t.w + d ? t.from : t.to; } return w - off;
  } };
}
/** "+0530" -> ms */
const away = (v) => { const m = /^\s*([+-])(\d\d)(\d\d)(\d\d)?\s*$/.exec(v); return m ? (m[1] === "-" ? -1000 : 1000) * (m[2] * 3600 + m[3] * 60 + +(m[4] ?? 0)) : null; };

// ---------- values ----------
/** "20261224", "20261224T093000", "20261224T093000Z" -> { w: wall, z: zone, date: only a day }, or null. */
function stamp(v, z) {
  const m = /^\s*(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(\d\d)?(Z)?)?\s*$/i.exec(v); if (!m || m[1] < 1000) return null;
  const w = Date.UTC(m[1], m[2] - 1, m[3]), d = new Date(w); if (d.getUTCMonth() !== m[2] - 1 || d.getUTCDate() !== +m[3]) return null;
  if (m[4] === undefined) return { w, z: LOCAL, date: true };
  return m[4] > 23 || m[5] > 59 || m[6] > 60 ? null : { w: w + m[4] * 60 * MIN + m[5] * MIN + Math.min(59, m[6] ?? 0) * 1000, z: m[7] ? UTC : z, date: false };
}
/** "P1DT2H" -> { days, ms }: days are days of the wall, hours are real ones. */
function length(v) {
  const m = /^\s*\+?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?\s*$/i.exec(v); if (!m) return null; const n = (i) => +(m[i] ?? 0);
  return { days: Math.min(YEARS, n(1) * 7 + n(2)), ms: Math.min(YEARS * DAY, n(3) * 60 * MIN + n(4) * MIN + n(5) * 1000) };
}
/** Clean, on one line, and a copy of its own: a piece of the text would keep all 5 MB of it in memory. */
const words = (v, line) => (" " + (v.includes("\\") ? v.replace(/\\([\\;,nN])/g, (_, c) => c === "n" || c === "N" ? "\n" : c) : v).split("\n").map((l) => l.trim()).filter(Boolean).join(line).replace(/\s+/g, " ").slice(0, LONGEST)).slice(1);
const NAMES = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"], EVERY = ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"], [DAILY, WEEKLY, MONTHLY] = [0, 1, 2];
function rule(v) {
  const p = new Map(v.toUpperCase().split(";").map((s) => s.split("=").map((x) => x.trim()))), f = EVERY.indexOf(p.get("FREQ")); if (f < 0) return null;
  const some = (l) => l.length ? l : null, whole = (k) => /^\d+$/.test(p.get(k) ?? "") ? Math.max(1, +p.get(k)) : null;
  const list = (k, most) => some((p.get(k) ?? "").split(",").filter(Boolean).map(Number).filter((n) => Number.isInteger(n) && n && Math.abs(n) <= most));
  return { f, n: whole("INTERVAL") ?? 1, count: whole("COUNT"), until: p.has("UNTIL") ? stamp(p.get("UNTIL"), LOCAL) : null, first: Math.max(0, NAMES.indexOf(p.get("WKST") ?? "MO")),
    days: some((p.get("BYDAY") ?? "").split(",").map((s) => /^\s*([+-]?\d{1,2})?(SU|MO|TU|WE|TH|FR|SA)\s*$/.exec(s)).filter((m) => m && !(m[1] && !+m[1])).map((m) => ({ n: +(m[1] ?? 0), d: NAMES.indexOf(m[2]) }))),
    dates: list("BYMONTHDAY", 31), months: list("BYMONTH", 12), weeks: list("BYWEEKNO", 53), ofYear: list("BYYEARDAY", 366), pos: list("BYSETPOS", 366) };
}

// ---------- the text ----------
/** -> { name, events }: the events are for between(), one for each entry of the file. What cannot be read is left out. */
export function parse(text) {
  let t = String(text ?? ""); if (!t.includes("\n")) t = t.replace(/\r/g, "\n"); t = t.replace(/\r?\n[ \t]/g, "");
  const all = [], own = new Map(); let name = "", e = null, inside = 0, zone = null, bit = null;   // inside: how deep in a part that is not ours (an alarm). zone, bit: the zone being told and a part of it
  // A zone that only the file knows may stand behind the events: it is looked up when a time is asked for.
  const mine = (n) => { const id = bareOf(n); let z = own.get(id); if (!z) own.set(id, z = { ms: (w) => (z.is ??= z.parts?.length ? told(z.parts) : LOCAL).ms(w) }); return z; };
  const done = () => { if (e?.start) all.push(e); e = null; };
  for (let i = 0, end, n = t.length; i < n; i = end + 1) {
    end = t.indexOf("\n", i); if (end < 0) end = n;
    let k = i, c = 0; while (k < end && (c = t.charCodeAt(k)) !== 58 && c !== 59) k++; if (k === end) continue;
    const key = t.slice(i, k).trim().toUpperCase();
    if (key === "BEGIN" || key === "END") {
      const part = t.slice(k + 1, end).trim().toUpperCase();
      if (part === "VTIMEZONE") { done(); inside = 0; if (key === "END" && zone?.id && !zoneOf(zone.id)) mine(zone.id).parts ??= zone.parts; zone = key === "BEGIN" ? { id: "", parts: [] } : null; bit = null; continue; }
      if (zone && (part === "STANDARD" || part === "DAYLIGHT")) { if (key === "BEGIN") bit = { start: null, rule: null, plus: null, from: null, to: null }; else { if (bit?.start && bit.to !== null) { bit.from ??= bit.to; zone.parts.push(bit); } bit = null; } continue; }
      if (part === "VEVENT") { zone = bit = null; if (key === "BEGIN") { done(); inside = 0; e = { uid: "", title: "", place: "", colour: undefined, start: null, end: null, dur: null, rule: null, plus: null, ex: null, id: null, turn: 0, off: false }; } else { done(); inside = 0; } }
      else if (part !== "VCALENDAR") inside = Math.max(0, inside + (key === "BEGIN" ? 1 : -1)); else if (key === "BEGIN") { e = null; inside = 0; }
      continue;
    }
    if (inside || !(zone ? ZONE : e ? MINE : CALS).has(key)) continue;
    let more = ""; if (c === 59) { let q = false, j = k + 1; for (; j < end; j++) { const x = t.charCodeAt(j); if (x === 34) q = !q; else if (x === 58 && !q) break; } if (j === end) continue; more = t.slice(k, j); k = j; }
    const v = t.slice(k + 1, end);
    if (zone) {
      if (key === "TZID") zone.id = v.trim(); else if (!bit) continue;
      else if (key === "DTSTART") bit.start = stamp(v, UTC); else if (key === "RRULE") bit.rule = rule(v); else if (key === "TZOFFSETFROM") bit.from = away(v); else if (key === "TZOFFSETTO") bit.to = away(v);
      else for (const s of v.split(",").slice(0, LONGEST)) { const x = stamp(s, UTC); if (x) (bit.plus ??= []).push(x); }
      continue;
    }
    if (!e) { name ||= words(v, " "); continue; }
    const tz = more && /;TZID=("[^"]*"|[^;]*)/i.exec(more), z = tz ? zoneOf(tz[1]) ?? mine(tz[1]) : LOCAL;
    switch (key) {
      case "UID": e.uid = words(v, ""); break;
      case "SUMMARY": e.title = words(v, " "); break;
      case "LOCATION": e.place = words(v, ", "); break;
      case "COLOR": { const s = v.trim().toLowerCase(); if (/^(#[\da-f]{6}|[a-z]{3,20})$/.test(s)) e.colour = words(s, ""); break; }
      case "DTSTART": e.start = stamp(v, z) ?? e.start; break;
      case "DTEND": e.end = stamp(v, z) ?? e.end; break;
      case "DURATION": e.dur = length(v) ?? e.dur; break;
      case "RRULE": e.rule = rule(v) ?? e.rule; break;
      case "RECURRENCE-ID": e.id = stamp(v, z) ?? e.id; break;
      case "SEQUENCE": e.turn = parseInt(v, 10) || 0; break;
      case "STATUS": e.off = v.trim().toUpperCase() === "CANCELLED"; break;
      case "EXDATE": for (const s of v.split(",")) { const x = stamp(s, z); if (x) (e.ex ??= []).push(x); } break;
      case "RDATE": for (const s of v.split(",")) { const [a, b] = s.split("/"), x = stamp(a, z); if (!x) continue; if (b) { x.dur = length(b); x.end = x.dur ? null : stamp(b, z); } (e.plus ??= []).push(x); } break;
    }
  }
  return { name, events: settle(all) };
}
const CALS = new Set(["X-WR-CALNAME", "NAME"]), ZONE = new Set(["TZID", "DTSTART", "RRULE", "RDATE", "TZOFFSETFROM", "TZOFFSETTO"]), MINE = new Set(["UID", "SUMMARY", "LOCATION", "COLOR", "DTSTART", "DTEND", "DURATION", "RRULE", "RDATE", "EXDATE", "RECURRENCE-ID", "SEQUENCE", "STATUS"]);

/** Newer copies replace older ones, single changed days replace those of their series, cancelled ones go. */
function settle(all) {
  const kept = new Map(), moved = new Map();
  for (const e of all) {
    let key = e.uid ? e.id ? `${e.uid}\n${e.id.w}` : e.uid : e;
    // Some programs give all their events the same name: only what is plainly the same event is replaced.
    const was = kept.get(key); if (was) { if (was.turn > e.turn) continue; if (was.turn === e.turn && !e.id && (was.start.w !== e.start.w || was.title !== e.title)) key = e; }
    kept.set(key, e);
  }
  for (const e of kept.values()) if (e.id && e.uid) moved.get(e.uid)?.push(e.id) ?? moved.set(e.uid, [e.id]);
  const out = [];
  for (const e of kept.values()) {
    if (e.off) continue;
    if (e.id) e.rule = e.plus = e.ex = null; else if (moved.has(e.uid)) e.ex = [...e.ex ?? [], ...moved.get(e.uid)];
    const all = e.start.date, d = e.dur, wide = e.end ? e.end.w - e.start.w : d ? d.days * DAY + d.ms : 0;
    e.days = all ? Math.max(1, Math.ceil(wide / DAY)) : 0;
    // Bounds in wall time; a day to each side is more than any zone is away.
    e.wide = all ? e.days * DAY : Math.max(0, wide) + DAY; e.lo = e.plus ? -Infinity : e.start.w - DAY; e.hi = e.rule || e.plus ? Infinity : e.start.w + e.wide + DAY;
    out.push(e);
  }
  return out;
}

// ---------- rules ----------
const weekday = (day) => ((day + 4) % 7 + 7) % 7, first = (y, m) => Date.UTC(y, m, 1) / DAY, size = (y, m) => first(y, m + 1) - first(y, m), ymd = (day) => { const d = new Date(day * DAY); return [d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()]; };
/** The weekdays asked for in the `len` days from `a`: all of them, or the second, or the last. */
function weekdays(a, len, days) {
  const out = [], z = a + len - 1;
  for (const { n, d } of days) {
    const one = a + (d - weekday(a) + 7) % 7, last = z - (weekday(z) - d + 7) % 7;
    if (!n) for (let x = one; x <= z; x += 7) out.push(x); else { const x = n > 0 ? one + 7 * (n - 1) : last + 7 * (n + 1); if (x >= a && x <= z) out.push(x); }
  }
  return out;
}
/** The rule of one event with its first day. begin(k): the first day of period k; find(k): the days in it; near(day): a period before `day`. */
function periods(e) {
  const r = e.rule, day = Math.floor(e.start.w / DAY), [y, m, date] = ymd(day), monday = day - (weekday(day) - r.first + 7) % 7, { f, n, days, dates, months } = r;
  const month = (y, m) => {
    const a = first(y, m), len = size(y, m);
    if (dates) { const l = dates.map((x) => x > 0 ? x : len + 1 + x).filter((x) => x > 0 && x <= len).map((x) => a + x - 1); return days ? l.filter((x) => weekdays(a, len, days).includes(x)) : l; }
    return days ? weekdays(a, len, days) : date <= len ? [a + date - 1] : [];
  };
  const fits = (x) => {
    if (days && !days.some((q) => q.d === weekday(x))) return false; if (!months && !dates) return true; const [y, m, d] = ymd(x);
    return (!months || months.includes(m + 1)) && (!dates || dates.some((q) => q === d || q === d - size(y, m) - 1));
  };
  const week = (y) => { const a = first(y, 0), late = (weekday(a) - r.first + 7) % 7; return a - late + (late > 3 ? 7 : 0); };   // the first one has four days or more in its year
  function year(y) {
    const a = first(y, 0), len = first(y + 1, 0) - a;
    if (r.ofYear) return r.ofYear.map((x) => x > 0 ? a + x - 1 : a + len + x).filter((x) => x >= a && x < a + len && fits(x));
    if (r.weeks) { const a = week(y), n = (week(y + 1) - a) / 7, want = days ? days.map((q) => q.d) : [weekday(day)]; return r.weeks.map((x) => x > 0 ? x : n + 1 + x).filter((x) => x > 0 && x <= n).flatMap((x) => [0, 1, 2, 3, 4, 5, 6].map((i) => a + (x - 1) * 7 + i)).filter((x) => want.includes(weekday(x)) && (!months || months.includes(ymd(x)[1] + 1))); }
    if (days && !dates && !months) return weekdays(a, len, days);
    return (months ?? (dates ? [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] : [m + 1])).filter((x) => x > 0).flatMap((x) => month(y, x - 1));
  }
  const some = f === DAILY ? (k) => [day + k * n].filter((x) => fits(x))
    : f === WEEKLY ? (k) => [0, 1, 2, 3, 4, 5, 6].map((i) => monday + k * 7 * n + i).filter((x) => (days ? days.some((q) => q.d === weekday(x)) : weekday(x) === weekday(day)) && (!months || months.includes(ymd(x)[1] + 1)))
    : f === MONTHLY ? (k) => { const [a, b] = ymd(first(y, m + k * n)); return months && !months.includes(b + 1) ? [] : month(a, b); } : (k) => year(y + k * n);
  return {
    begin: f === DAILY ? (k) => day + k * n : f === WEEKLY ? (k) => monday + k * 7 * n : f === MONTHLY ? (k) => first(y, m + k * n) : (k) => first(y + k * n, 0),
    near(x) { const [a, b] = ymd(x); return Math.max(0, Math.floor((f === DAILY ? x - day : f === WEEKLY ? (x - monday) / 7 : f === MONTHLY ? (a - y) * 12 + b - m : a - y) / n) - 1); },
    find(k) { let l = [...new Set(some(k))].sort((a, b) => a - b); if (r.pos) l = [...new Set(r.pos.map((p) => l[p > 0 ? p - 1 : l.length + p]))].filter((x) => x !== undefined).sort((a, b) => a - b); return l; },
  };
}
/** fn(wall) for each time after the first one that the rule gives from wall `a` to wall `b`. fn says true to end. A week may begin in the year before its own. */
function walk(e, p, a, b, fn, budget = null) {
  const from = e.start.w, time = from - Math.floor(from / DAY) * DAY, most = Math.min(b / DAY, FAR);
  for (let k = a > from ? p.near(Math.floor(a / DAY)) : 0, i = 0; i < STEPS && p.begin(k) - 7 <= most && !(budget && --budget.left < 0); k++, i++) for (const day of p.find(k)) { const w = day * DAY + time; if (w > from && w <= b && fn(w)) return; }
}
/** The last time of a rule that says how many there are. The first day of the event is always one of them. */
function lastOf(e, p, budget) {
  const r = e.rule; let left = r.count - 1, last = e.start.w; if (!left) return last;
  if (r.f <= WEEKLY && !r.dates && !r.months && !r.pos) {   // these can be counted without going through them
    if (!r.days) return last + left * r.n * (r.f === WEEKLY ? 7 : 1) * DAY;
    if (r.f === WEEKLY || r.n === 1) {
      const day = Math.floor(last / DAY), at = (weekday(day) - r.first + 7) % 7, in7 = [...new Set(r.days.map((q) => (q.d - r.first + 7) % 7))].sort((a, b) => a - b), now = in7.filter((x) => x > at);
      if (left <= now.length) return last + (now[left - 1] - at) * DAY; left -= now.length + 1;
      return last + (7 * r.n * (1 + Math.floor(left / in7.length)) + in7[left % in7.length] - at) * DAY;
    }
  }
  walk(e, p, last, Infinity, (w) => { last = w; return !--left; }, budget); return last;
}

/** The appointments that touch the time from `from` to `to` (ms), in their order: { uid, title, place, start, end, all, colour? }. Those of whole days
 *  begin and end at midnight of this PC. */
export function between(events, from, to) {
  const out = [], budget = { left: COUNTED };
  for (const e of events) if (e.lo < to && e.hi > from) {
    const { start: s, rule: r } = e, seen = r || e.plus ? new Set() : null;
    const put = (w, z = s.z, own = e) => {
      let a, b; const none = !own.end && !own.dur;
      if (s.date) { w = Math.floor(w / DAY) * DAY; a = LOCAL.ms(w); b = LOCAL.ms(w + e.days * DAY); }
      else { a = z.ms(w); b = own === e || none ? e.dur && !e.end ? z.ms(w + e.dur.days * DAY) + e.dur.ms : a + (e.span ??= e.end ? Math.max(0, e.end.z.ms(e.end.w) - s.z.ms(s.w)) : 0) : own.dur ? z.ms(w + own.dur.days * DAY) + own.dur.ms : Math.max(a, own.end.z.ms(own.end.w)); }
      if (a >= to || (b > a ? b <= from : a < from) || seen?.has(a) || (e.ex && gone(e, w, a))) return;
      seen?.add(a); out.push({ uid: e.uid, title: e.title, place: e.place, start: a, end: b, all: s.date, ...(e.colour && { colour: e.colour }) });
    };
    put(s.w); if (!seen) continue;
    if (r) {
      const p = e.periods ??= periods(e), u = r.until, ends = Math.min(r.count ? e.last ??= lastOf(e, p, budget) : Infinity, u ? u.w + DAY : Infinity), a = from - e.wide - DAY, b = Math.min(to + DAY, ends);
      const till = !u ? null : u.date || s.date || u.z === LOCAL ? (w) => w < u.w + (u.date ? DAY : 1) : (w) => s.z.ms(w) <= u.w;
      if (a <= ends) walk(e, p, a, b, (w) => { if (!till || till(w)) put(w); });
    }
    for (const x of e.plus ?? []) if (x.w - DAY < to && x.w + (x.end ? x.end.w - x.w : x.dur ? x.dur.days * DAY + x.dur.ms : e.wide) + DAY > from) x.date && !s.date ? put(x.w + s.w - Math.floor(s.w / DAY) * DAY) : put(x.w, x.z, x);
  }
  return out.sort((a, b) => a.start - b.start || b.all - a.all || a.end - b.end || (a.title < b.title ? -1 : a.title > b.title ? 1 : 0));
}
/** Left out by an EXDATE, or told by an entry of its own. A bare date takes away that day. */
function gone(e, w, at) {
  const o = e.gone ??= { days: new Set(e.ex.filter((x) => x.date || e.start.date).map((x) => Math.floor(x.w / DAY))), at: new Set(e.start.date ? [] : e.ex.filter((x) => !x.date).map((x) => x.z.ms(x.w))) };
  return o.at.has(at) || o.days.has(Math.floor(w / DAY));
}
