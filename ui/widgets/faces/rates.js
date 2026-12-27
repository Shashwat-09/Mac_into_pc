// What one of a currency costs in others, after the daily rates of the European Central Bank. Nothing in it can be clicked.
import { data, el, sampleDay, setText } from "../kit.js";

const ROWS = { s: 1, m: 3, l: 7 }, OLD_DAYS = 7, DAY_MS = 864e5;
/** These stand first where one is chosen. The first that has a rate also stands in for a base without one. */
const FIRST = ["USD", "INR", "EUR", "GBP", "AED", "JPY", "SGD", "AUD"];
/** What the bank usually names: to choose from while there is no answer. */
const BANK = "AUD BRL CAD CHF CNY CZK DKK EUR GBP HKD HUF IDR ILS INR ISK JPY KRW MXN MYR NOK NZD PHP PLN RON SEK SGD THB TRY USD ZAR".split(" ");
/** The country is mostly in the code (IN R). What it does not say: */
const MORE = { EUR: "AT BE BG CY DE EE ES FI FR GR HR IE IT LT LU LV MT NL PT SI SK", CHF: "LI" }, ALSO = { USD: "America", GBP: "England Scotland Wales Britain UK", AED: "Dubai UAE", EUR: "Europe" };
/** What the gallery shows, whatever the rates are. */
const sample = () => ({ date: sampleDay(), before: sampleDay(-1), rates: { USD: 1.1712, INR: 105.42, GBP: .8741, AED: 4.3011, JPY: 183.9, SGD: 1.514, AUD: 1.768 }, old: { USD: 1.1698, INR: 105.11, GBP: .8755, AED: 4.296, JPY: 184.6, SGD: 1.5101, AUD: 1.7712 } });

// ---------- names ----------
const names = new Intl.DisplayNames("en", { type: "currency" }), lands = new Intl.DisplayNames("en", { type: "region" });
const ask = (from, code) => { try { return from.of(code) ?? code; } catch { return code; } };   // it throws at what cannot be a code
const nameOf = (code) => ask(names, code);
const signOf = (code) => { try { return [...new Intl.NumberFormat("en", { style: "currency", currency: code, currencyDisplay: "narrowSymbol" }).formatToParts(1).find((p) => p.type === "currency").value].slice(0, 2).join(""); } catch { return code.slice(0, 2); } };
const landsOf = (code) => [code.slice(0, 2), ...(MORE[code]?.split(" ") ?? [])].map((c) => ask(lands, c));

// ---------- figures ----------
/** What one euro buys, 0 when nobody knows. */
const worth = (set, code) => { const v = code === "EUR" ? 1 : set?.[code]; return v > 0 && v < Infinity ? v : 0; };
/** Four decimals say too little about what is worth a hundredth or less: there it is three figures. */
const digits = (v) => { if (v < .01) return { minimumSignificantDigits: 3, maximumSignificantDigits: 3, numberingSystem: "latn" }; const n = v >= 10_000 ? 0 : v >= 1 ? 2 : 4; return { minimumFractionDigits: n, maximumFractionDigits: n, numberingSystem: "latn" }; };
const LEAST = .000001, tiny = (v) => v < LEAST;
const figure = (v) => tiny(v) ? "<" + new Intl.NumberFormat(navigator.language, { maximumFractionDigits: 6, numberingSystem: "latn" }).format(LEAST) : new Intl.NumberFormat(navigator.language, digits(v)).format(v);
const percent = (k) => new Intl.NumberFormat(navigator.language, { style: "percent", minimumFractionDigits: 2, maximumFractionDigits: 2, numberingSystem: "latn" }).format(k);
/** "90.01 Indian rupees", for the sentence: English, as all of it. */
function money(v, code, more = digits(v)) {
  if (tiny(v)) return "less than " + money(LEAST, code, { minimumFractionDigits: 6, maximumFractionDigits: 6 });
  try { return new Intl.NumberFormat("en", { style: "currency", currency: code, currencyDisplay: "name", ...more }).format(v); } catch { return `${new Intl.NumberFormat("en", more).format(v)} ${code}`; }
}
/** How wide a figure is in its own type size, a little generous: so its size is known before it is in the page. */
const wide = (s) => [...s].reduce((n, c) => n + (/[\d<]/.test(c) ? .66 : .33), 0);

// ---------- days ----------
const noon = (date) => new Date(date + "T12:00");
const dayOf = (date, year) => { const d = noon(date ?? ""); return isNaN(d) ? "" : d.toLocaleDateString("en-GB", { day: "numeric", month: "long", ...(year ? { year: "numeric" } : {}) }); };

// ---------- choosing ----------
/** All codes with a rate, the usual ones first, then by name. */
function there(got) {
  const has = Object.keys(got?.rates ?? {}).filter((c) => c !== "EUR" && worth(got.rates, c)), all = has.length ? ["EUR", ...has] : BANK;
  return [...FIRST.filter((c) => all.includes(c)), ...all.filter((c) => !FIRST.includes(c)).sort((a, b) => nameOf(a).localeCompare(nameOf(b), "en"))];
}
const pick = (code) => ({ name: nameOf(code), code });
const plain = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase(), split = (s) => plain(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean);
/** 1 USD in USD says nothing: in the place of the base stands the first usual one that is not there yet. */
function without(base, list) {
  const next = FIRST.find((c) => c !== base && !list.some((v) => v.code === c)); return list.flatMap((v) => v.code !== base ? [v] : next ? [pick(next)] : []);
}
/** Each word begins a word of the code, the name or a country. A match of the code comes first, then of the name. */
function find(words, base) { return seek(words).filter((f) => f.value.code !== base); }
function seek(words) {
  const asked = split(words); if (!asked.length) return words?.trim() ? [] : there(data.rates).filter((c) => FIRST.includes(c)).map((c) => ({ name: nameOf(c), note: `${c}, ${landsOf(c)[0]}`, value: pick(c) }));
  const rank = (code) => [[code], [code, nameOf(code)], [code, nameOf(code), ...landsOf(code), ALSO[code] ?? ""]].findIndex((of) => { const has = split(of.join(" ")); return asked.every((w) => has.some((h) => h.startsWith(w))); });
  return there(data.rates).map((code) => [rank(code), code]).filter(([r]) => r >= 0).sort((a, b) => a[0] - b[0]).map(([, code]) => ({ name: nameOf(code), note: `${code}, ${landsOf(code)[0]}`, value: pick(code) }));
}

export const rates = {
  kind: "rates", name: "Currencies", says: "What one currency costs in others.", sizes: ["s", "m", "l"], needs: ["rates"],
  start: { base: "USD", list: FIRST.slice(1).map(pick) },
  options: [
    { key: "base", label: "One", type: "choice", get choices() { return there(data.rates).map((c) => [c, nameOf(c)]); }, also: (base, opt) => Array.isArray(opt.list) && opt.list.some((v) => v?.code === base) ? { list: without(base, opt.list) } : {} },   // asked when the options open
    { key: "list", label: "In", type: "picks", count: (size) => ROWS[size] ?? 1, find: async (words, opt) => find(words, opt?.base) },
  ],
  make(ctx) {
    const s = ctx.size === "s", hide = { "aria-hidden": "true" }, chosen = [...new Map((Array.isArray(ctx.opt.list) ? ctx.opt.list : []).filter((v) => typeof v?.code === "string" && v.code).map((v) => [v.code, v])).values()];
    const one = el("b", { class: "fx-one" }), its = el("span", { class: "fx-name" }), head = el("div", { class: "fx-head", ...hide }, one, its);
    // The nodes stay; an answer only writes into them.
    const rows = chosen.slice(0, ROWS[ctx.size]).map(() => {
      const r = { words: el("span", { class: "sr" }), tile: el("span", { class: "fx-tile", ...hide }), code: el("b", { class: "fx-code" }), name: el("span", { class: "fx-name", dir: "auto" }), value: el("b", { class: "fx-value" }), arrow: el("span", { class: "fx-arrow" }), by: el("span") };
      r.move = el("span", { class: "fx-move" }, r.arrow, r.by);
      r.node = el("div", { class: "fx-row", role: s ? null : "listitem" }, r.words, r.tile, el("span", { class: "fx-line", ...hide }, r.code, r.value), el("span", { class: "fx-line", ...hide }, r.name, r.move)); return r;
    });
    const list = el("div", { class: "fx-rows", role: s ? null : "list" }, ...rows.map((r) => r.node)), date = el("span", { class: "fx-date" }), bank = el("span"), foot = el("p", { class: "fx-foot" }, bank, date);
    const body = el("div", { class: "fx-all" }, head, list, foot), title = el("b"), why = el("span"), none = el("div", { class: "fx-none" }, title, why);
    const own = ctx.preview ? sample() : null; let today = null;

    function draw() {
      const got = own ?? ctx.data.rates, codes = there(got), base = codes.includes(ctx.opt.base) ? ctx.opt.base : codes[0], others = without(base, chosen);
      const known = Object.keys(got?.rates ?? {}).some((c) => worth(got.rates, c)), empty = !known || !others.length; body.hidden = empty; none.hidden = !empty;
      if (empty) { setText(title, known ? "No currency chosen" : "No rates yet"); setText(why, known ? "Choose some in the options of this widget." : "The European Central Bank gives them once a day."); return; }
      const before = got.before && got.old ? dayOf(got.before) : "", price = (set, code) => worth(set, base) && worth(set, code) / worth(set, base);
      setText(one, "1 " + base); setText(its, short(base)); if (!s) list.setAttribute("aria-label", `${money(1, base, { maximumFractionDigits: 0 })} in other currencies`);
      rows.forEach((r, i) => {
        const v = others[i]; r.node.hidden = !v; if (!v) return;
        const code = v.code, name = short(code) === code ? String(v.name ?? "") : short(code), now = price(got.rates, code), was = before && price(got.old, code), k = now && was ? now / was - 1 : null;
        const way = k == null ? "" : Math.abs(k) < .00005 ? "same" : k > 0 ? "up" : "down", text = now ? figure(now) : "–";   // what would read 0.00% is no change
        setText(r.tile, signOf(code)); setText(r.code, code); setText(r.name, name === code ? "" : name); setText(r.value, text); r.value.style.setProperty("--wide", wide(text).toFixed(2));
        r.move.dataset.way = way; setText(r.arrow, { up: "▲", down: "▼", same: "–" }[way] ?? ""); setText(r.by, !way ? "" : way === "same" ? "Unchanged" : (s ? { up: "Up ", down: "Down " }[way] : "") + percent(Math.abs(k)));
        const since = !way ? "" : way === "same" ? `, unchanged since ${before}` : `, ${way} ${(Math.abs(k) * 100).toFixed(2)} percent since ${before}`;
        setText(r.words, now ? `${money(1, base, { maximumFractionDigits: 0 })} is ${money(now, code)}${since}.` : `There is no rate for ${name && name !== code ? "the " + name : code}.`);
      });
      const day = noon(got.date ?? ""), old = Math.round((noon(iso(today)) - day) / DAY_MS) > OLD_DAYS, said = dayOf(got.date, old && day.getFullYear() !== today.getFullYear());
      setText(bank, "European Central Bank" + (said ? ", " : "")); setText(date, said); foot.classList.toggle("old", old);
    }
    // Asked each minute, drawn again only on another day: then the rates may have become old.
    ctx.every("minute", (d) => { if (today?.toDateString() === d.toDateString()) return; const first = !today; today = d; if (!first) draw(); });
    ctx.on("rates", draw);
    return { node: [body, none] };
  },
};
const two = (n) => String(n).padStart(2, "0"), iso = (d) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
/** For the card: the long name of the dirham has no place in the small ones. */
const short = (code) => nameOf(code).replace("United Arab Emirates", "UAE");
