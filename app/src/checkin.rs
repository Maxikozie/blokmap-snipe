//! Je reservaties als reeksen aaneensluitende blokken, met hun check-in. Zuiver rekenwerk: geen netwerk, geen
//! bestanden, geen klok. Het venster "Mijn reservaties" en de Incheckwacht gebruiken allebei deze uitkomst.
//!
//! De regel, zoals de site ze toont: één check-in per reeks blokken die op elkaar aansluiten (zelfde locatie,
//! zelfde dag, einde van het ene = start van het volgende, Created/Present). Het venster loopt van
//! anker − `reservationScanPeriodStart` tot anker + `reservationScanPeriodEnd`, met anker = de latere van de start en
//! het aanmaken van het eerste blok, volgens de zone van dat eerste blok. Alleen zones met `isReservationScannable`
//! zetten een gemiste check-in op Absent.
//!
//! Wat Blokmap niet gaf, blijft onbekend: geen gegokte locatie, zone-regel of uiterste tijd.
use crate::api::{self, bxl_ms};
use crate::util::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// Eén reservatie (één blok) van jou.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resv {
    /// UUID van Blokmap.
    pub id: String,
    /// Pending | Queued | Created | Rejected | Absent | Present
    pub state: String,
    pub day: String,
    /// "08:30" (klok in Brussel)
    pub start_time: String,
    pub end_time: String,
    /// Begin en einde (ms). Eindigt een blok om middernacht, dan is dat de volgende dag.
    pub starts_at: i64,
    pub ends_at: i64,
    /// Het openingsblok (`openingTimeId`).
    pub slot_id: Option<i64>,
    pub zone_id: Option<i64>,
    pub zone_name: String,
    pub seat: Option<String>,
    /// None = onbekend (Blokmap gaf ze niet en ze is niet terug te vinden).
    pub loc_id: Option<i64>,
    pub loc_name: String,
    pub created_at: Option<i64>,
    /// Namen van de anderen in de groep (study buddies), nooit jij zelf.
    pub buddies: Vec<String>,
}

/// De check-in-regel van een zone. Alleen wat Blokmap echt gaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneRule { pub scannable: bool, pub scan_start_sec: i64, pub scan_end_sec: i64 }
impl ZoneRule {
    /// None als Blokmap niet zei of de zone een check-in vraagt, of (bij een zone mét check-in) niet tot wanneer.
    pub fn from_zone(z: &api::Zone) -> Option<ZoneRule> {
        if !z.scannable? { return Some(ZoneRule { scannable: false, scan_start_sec: 0, scan_end_sec: 0 }); }
        Some(ZoneRule { scannable: true, scan_start_sec: z.scan_start_sec?, scan_end_sec: z.scan_end_sec? })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Created of Present: je hebt een plaats.
    Placed,
    /// Queued of Pending: Blokmap verwerkt de aanvraag nog.
    Waiting,
    /// Absent: check-in gemist, de plaats is vrijgegeven.
    Missed,
}
pub fn kind_of(state: &str) -> Option<Kind> {
    match state {
        "Created" | "Present" => Some(Kind::Placed),
        "Queued" | "Pending" => Some(Kind::Waiting),
        "Absent" => Some(Kind::Missed),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CheckIn {
    /// Je bent al ingecheckt (een blok van de reeks is Present).
    Done,
    /// De zone vraagt geen check-in.
    NotNeeded,
    /// Niet te zeggen (zone-regel onbekend, of nog geen plaats).
    Unknown,
    /// Inchecken kan van `opens` tot `closes` (ms).
    Window { opens: i64, closes: i64 },
}

/// Een reeks aaneensluitende blokken van dezelfde soort: één check-in.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    /// "{dag}|{locatie of ?}|{start eerste blok}": blijft gelijk zolang de reeks er is.
    pub key: String,
    pub kind: Kind,
    pub loc_id: Option<i64>,
    pub loc_name: String,
    pub day: String,
    pub blocks: Vec<Resv>,
    pub checkin: CheckIn,
    /// Bij een venster: het vroegst mogelijke einde van de check-in. Gelijk aan `closes` als het anker zeker is;
    /// anders `closes` min (anker − start). Toon en waarschuw met deze tijd: ze is nooit te laat.
    pub earliest_closes: Option<i64>,
    /// Waar het venster van uitgaat: de latere van de start en het aanmaken (of eerst gezien) van het eerste blok.
    pub anchor: i64,
    /// Het anker is zeker: het eerste blok heeft `createdAt`, of de app zag het al vóór de start.
    /// Zonder dat kan het echte venster vroeger sluiten dan berekend en mag de Incheckwacht niets vrijgeven.
    pub anchor_sure: bool,
    /// Alle blokken Created, elke zone-regel gekend en met check-in, locatie gekend, geen buddies, een venster, en
    /// niets dat een blok ervoor kan verbergen (een rij van die dag en locatie die eindigt waar de reeks begint, of
    /// een rij die de app niet kon lezen of niet begrijpt).
    pub guardable: bool,
    /// Er kan een blok vóór deze reeks verborgen zijn (zie `guardable`): dan nooit vrijgeven.
    pub doubtful: bool,
    pub buddies: Vec<String>,
}

// ───────────────────────── lezen ─────────────────────────
/// Openingsblokken van locaties die de app kent, om een reservatie zonder locatie of uren aan te vullen.
#[derive(Default)]
pub struct Hints { slots: HashMap<i64, HintSlot> }
struct HintSlot { loc: i64, day: String, start: String, end: String }
impl Hints {
    pub fn add(&mut self, slot_id: i64, loc: i64, day: &str, start_time: &str, end_time: &str) {
        self.slots.insert(slot_id, HintSlot { loc, day: day.to_string(), start: start_time.to_string(), end: end_time.to_string() });
    }
}

/// "8:30", "08:30" of "08:30:00" → "08:30".
fn hm(s: &str) -> Option<String> {
    let mut p = s.trim().split(':');
    let h: u32 = p.next()?.trim().parse().ok()?;
    let m: u32 = p.next()?.trim().get(..2)?.parse().ok()?;
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}
fn st<'a>(v: Option<&'a Value>, k: &str) -> Option<&'a str> { v?.get(k)?.as_str().map(|x| x.trim()).filter(|x| !x.is_empty()) }
/// Een getal (of een getal als tekst).
fn num(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    v.as_i64().or_else(|| v.as_str().and_then(|x| x.trim().parse().ok()))
}
/// Een naam: gewone tekst of een vertaling { nl, en, … }.
fn name_of(v: Option<&Value>) -> String {
    let Some(v) = v else { return String::new() };
    if let Some(s) = v.as_str() { return s.trim().to_string(); }
    ["nl", "en", "fr", "de"].iter().find_map(|l| v.get(l)?.as_str().map(|x| x.trim()).filter(|x| !x.is_empty())).unwrap_or("").to_string()
}
/// De locatie zoals de reservatie ze zelf meegeeft (eerste treffer telt), zonder openingsuren.
pub fn row_loc(x: &Value) -> Option<i64> {
    num(x.get("location").and_then(|l| l.get("id")))
        .or_else(|| num(x.get("locationId")))
        .or_else(|| num(x.get("zone").and_then(|z| z.get("locationId"))))
        .or_else(|| num(x.get("openingTime").and_then(|o| o.get("locationId"))))
}
/// Uren uit de reservatie zelf, of anders uit het meegegeven openingsblok (als dat op dezelfde dag valt).
fn own_times(x: &Value, day: &str) -> Option<(String, String)> {
    if let (Some(a), Some(b)) = (st(Some(x), "startTime").and_then(hm), st(Some(x), "endTime").and_then(hm)) { return Some((a, b)); }
    let o = x.get("openingTime")?;
    if st(Some(o), "day").is_some_and(|d| d != day) { return None; }
    Some((st(Some(o), "startTime").and_then(hm)?, st(Some(o), "endTime").and_then(hm)?))
}
/// Heeft deze reservatie de openingsuren van haar locatie nodig (geen locatie of geen uren)?
pub fn needs_hint(x: &Value) -> bool {
    row_loc(x).is_none() || own_times(x, st(Some(x), "day").unwrap_or("")).is_none()
}

impl Resv {
    /// Leest één reservatie. None = onbruikbaar (geen id, dag of uren): de aanroeper telt die.
    pub fn from(x: &Value, me_id: &str, hints: &Hints) -> Option<Resv> {
        let id = x.get("id").and_then(id_str)?.trim().to_string();
        let day = st(Some(x), "day")?.to_string();
        parse_day(&day)?;
        let slot_id = num(x.get("openingTimeId")).or_else(|| num(x.get("openingTime").and_then(|o| o.get("id"))));
        // VEILIGHEID: een openingsblok uit de hints telt alleen als het op dezelfde dag valt.
        let hint = slot_id.and_then(|s| hints.slots.get(&s)).filter(|h| h.day == day);
        let (start_time, end_time) = own_times(x, &day).or_else(|| Some((hm(&hint?.start)?, hm(&hint?.end)?)))?;
        let starts_at = bxl_ms(&day, &start_time)?;
        let ends_at = if end_time <= start_time { bxl_ms(&add_days(&day, 1), &end_time)? } else { bxl_ms(&day, &end_time)? };
        let loc_id = row_loc(x).or_else(|| hint.map(|h| h.loc));
        let zone = x.get("zone");
        let mut buddies: Vec<String> = Vec::new();
        for g in x.get("group").and_then(|g| g.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
            // Alleen je eigen profiel is geen buddy. Zonder profiel-id is niet te zeggen of jij het bent, en zonder
            // naam blijft het toch iemand anders: allebei tellen als buddy (voorzichtig).
            if g.get("profileId").and_then(id_str).is_some_and(|p| p == me_id) { continue; }
            let n = name_of(g.get("name"));
            let n = if n.is_empty() { "iemand".to_string() } else { n };
            if !buddies.contains(&n) { buddies.push(n); }
        }
        Some(Resv {
            id,
            state: st(Some(x), "state").unwrap_or("").to_string(),
            day,
            start_time,
            end_time,
            starts_at,
            ends_at,
            slot_id,
            zone_id: num(x.get("zoneId")).or_else(|| num(zone.and_then(|z| z.get("id")))),
            zone_name: name_of(zone.and_then(|z| z.get("name"))),
            seat: x.get("seatNumber").and_then(id_str),
            loc_id,
            loc_name: name_of(x.get("location").and_then(|l| l.get("name"))),
            created_at: x.get("createdAt").and_then(parse_iso_v),
            buddies,
        })
    }
}
/// Een reservatie die de app niet (helemaal) kon lezen: onbruikbaar, of in een toestand die ze niet kent. Ze kan
/// het begin van een reeks verbergen, dus op die dag (en locatie, als die gekend is) geeft de wacht niets vrij.
/// Geen dag = elke dag.
#[derive(Clone, Debug, PartialEq)]
pub struct Doubt { pub day: Option<String>, pub loc: Option<i64> }
impl Doubt {
    fn covers(&self, day: &str, loc: Option<i64>) -> bool {
        self.day.as_deref().is_none_or(|d| d == day) && (self.loc.is_none() || loc.is_none() || self.loc == loc)
    }
}

/// Alle bruikbare reservaties + wat er wegviel (om één keer te loggen, en om die dag niet te bewaken).
pub fn parse_rows(rows: &[Value], me_id: &str, hints: &Hints) -> (Vec<Resv>, Vec<Doubt>) {
    let mut out: Vec<Resv> = Vec::new();
    let mut doubts: Vec<Doubt> = Vec::new();
    for x in rows {
        match Resv::from(x, me_id, hints) {
            Some(r) => out.push(r),
            None => doubts.push(Doubt { day: st(Some(x), "day").filter(|d| parse_day(d).is_some()).map(|d| d.to_string()), loc: row_loc(x) }),
        }
    }
    (out, doubts)
}
/// Een toestand die de app niet kent (Rejected kent ze wel: die houdt niets vast).
pub fn unknown_state(state: &str) -> bool { state != "Rejected" && kind_of(state).is_none() }
/// Toont "Mijn reservaties" deze reeks nog? Zolang een van haar blokken niet langer dan 15 min voorbij is, en een
/// gemiste reeks de hele dag. Pas na het opdelen in reeksen toepassen, op hele reeksen.
pub fn visible(s: &Series, now: i64, today: &str) -> bool {
    s.blocks.iter().any(|b| b.ends_at > now - 15 * 60_000) || (s.kind == Kind::Missed && s.day == today)
}

// ───────────────────────── reeksen ─────────────────────────
/// Deelt je reservaties op in reeksen. `rules` = zone-id → regel (ontbreekt = onbekend), `seen` = reservatie-id →
/// wanneer de app ze voor het eerst zag (ms). Afgewezen reservaties tellen niet mee. Volgorde: op starttijd.
/// VEILIGHEID: geef alle rijen van de dag mee, ook blokken die al voorbij zijn: een reeks wordt uit al haar blokken
/// gemaakt (een ingecheckt eerste blok dat al voorbij is, maakt de reeks nog altijd "ingecheckt").
pub fn series(rows: Vec<Resv>, rules: &HashMap<i64, ZoneRule>, seen: &HashMap<String, i64>) -> Vec<Series> { series_with(rows, &[], rules, seen) }
/// Zoals `series`, met de rijen die de app niet kon lezen (`parse_rows`).
pub fn series_with(rows: Vec<Resv>, doubts: &[Doubt], rules: &HashMap<i64, ZoneRule>, seen: &HashMap<String, i64>) -> Vec<Series> {
    let mut doubts = doubts.to_vec();
    for r in rows.iter().filter(|r| unknown_state(&r.state)) { doubts.push(Doubt { day: Some(r.day.clone()), loc: r.loc_id }); }
    let all = rows.clone();
    let mut rows: Vec<(Kind, Resv)> = rows.into_iter().filter_map(|r| Some((kind_of(&r.state)?, r))).collect();
    rows.sort_by(|(_, a), (_, b)| (a.loc_id, &a.day, a.starts_at, &a.id).cmp(&(b.loc_id, &b.day, b.starts_at, &b.id)));
    let mut out: Vec<Series> = Vec::new();
    let mut cur: Vec<Resv> = Vec::new();
    let mut cur_kind = Kind::Placed;
    let ctx = Ctx { all: &all, doubts: &doubts, rules, seen };
    for (k, r) in rows {
        // Zelfde soort, zelfde locatie (allebei gekend en gelijk, of allebei onbekend), zelfde dag, sluit aan.
        let joins = cur.last().is_some_and(|p| cur_kind == k && p.loc_id == r.loc_id && p.day == r.day && p.end_time == r.start_time);
        if !joins && !cur.is_empty() { out.push(make(cur_kind, std::mem::take(&mut cur), &ctx)); }
        cur_kind = k;
        cur.push(r);
    }
    if !cur.is_empty() { out.push(make(cur_kind, cur, &ctx)); }
    out.sort_by(|a, b| (a.blocks[0].starts_at, &a.key).cmp(&(b.blocks[0].starts_at, &b.key)));
    out
}
struct Ctx<'a> { all: &'a [Resv], doubts: &'a [Doubt], rules: &'a HashMap<i64, ZoneRule>, seen: &'a HashMap<String, i64> }
fn make(kind: Kind, blocks: Vec<Resv>, c: &Ctx) -> Series {
    let (rules, seen) = (c.rules, c.seen);
    let first = &blocks[0];
    let key = format!("{}|{}|{}", first.day, first.loc_id.map(|l| l.to_string()).unwrap_or_else(|| "?".into()), first.start_time);
    let mut buddies: Vec<String> = Vec::new();
    for n in blocks.iter().flat_map(|b| b.buddies.iter()) { if !buddies.contains(n) { buddies.push(n.clone()); } }
    // Zonder createdAt telt het moment waarop de app de reservatie voor het eerst zag: dat ligt nooit vóór het
    // echte aanmaken, dus het berekende venster sluit nooit vroeger dan het echte.
    let first_seen = seen.get(&first.id).copied();
    let anchor = first.starts_at.max(first.created_at.or(first_seen).unwrap_or(first.starts_at));
    let anchor_sure = first.created_at.is_some() || first_seen.is_some_and(|s| s < first.starts_at);
    let rule_of = |b: &Resv| b.zone_id.and_then(|z| rules.get(&z)).copied();
    let checkin = if kind != Kind::Placed {
        CheckIn::Unknown
    } else if blocks.iter().any(|b| b.state == "Present") {
        CheckIn::Done
    } else {
        match rule_of(first) {
            None => CheckIn::Unknown,
            // Geen check-in in de zone van het eerste blok, maar een later blok vraagt er (misschien) wel een: wat
            // Blokmap dan doet, is niet gekend.
            Some(r) if !r.scannable => if blocks[1..].iter().all(|b| rule_of(b).is_some_and(|x| !x.scannable)) { CheckIn::NotNeeded } else { CheckIn::Unknown },
            Some(r) => CheckIn::Window { opens: anchor - r.scan_start_sec * 1000, closes: anchor + r.scan_end_sec * 1000 },
        }
    };
    // Is het anker niet zeker, dan kan het echte venster tot (anker − start) vroeger sluiten.
    let earliest_closes = match checkin { CheckIn::Window { closes, .. } => Some(if anchor_sure { closes } else { closes - (anchor - first.starts_at) }), _ => None };
    // VEILIGHEID: kan er een blok vóór het eerste verborgen zijn? Een andere rij van dezelfde dag en locatie (of
    // zonder locatie), in welke toestand ook, die eindigt waar deze reeks begint (of eroverheen loopt). Of een rij
    // die de app niet kon lezen of waarvan ze de toestand niet kent, op die dag en locatie.
    let hidden = c.all.iter().any(|r| !blocks.iter().any(|b| b.id == r.id) && r.day == first.day && (r.loc_id == first.loc_id || r.loc_id.is_none())
        && r.starts_at < first.starts_at && r.ends_at >= first.starts_at)
        || c.doubts.iter().any(|d| d.covers(&first.day, first.loc_id));
    let guardable = blocks.iter().all(|b| b.state == "Created" && rule_of(b).is_some_and(|r| r.scannable))
        && first.loc_id.is_some() && buddies.is_empty() && matches!(checkin, CheckIn::Window { .. }) && !hidden;
    Series { key, kind, loc_id: first.loc_id, loc_name: first.loc_name.clone(), day: first.day.clone(), checkin, earliest_closes, anchor, anchor_sure, guardable, doubtful: hidden, buddies, blocks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ME: &str = "me-1";
    const D: &str = "2026-12-15"; // wintertijd: Brussel = UTC + 1
    fn row(id: &str, state: &str, start: &str, end: &str, zone: i64) -> Value {
        json!({ "id": id, "state": state, "day": D, "startTime": start, "endTime": end, "zoneId": zone, "openingTimeId": 800 + zone,
            "seatNumber": 12, "createdAt": "2026-12-01T10:00:00Z", "location": { "id": 70, "name": "Boekentoren" },
            "zone": { "id": zone, "name": { "nl": "Tafel A" }, "locationId": 70 },
            "group": [{ "profileId": ME, "name": "Ik Zelf", "isRequester": true, "state": state }] })
    }
    fn parse(rows: &[Value]) -> Vec<Resv> { let (v, n) = parse_rows(rows, ME, &Hints::default()); assert!(n.is_empty()); v }
    fn rules() -> HashMap<i64, ZoneRule> {
        HashMap::from([(1, ZoneRule { scannable: true, scan_start_sec: 1800, scan_end_sec: 1800 }), (2, ZoneRule { scannable: false, scan_start_sec: 0, scan_end_sec: 0 }),
            (3, ZoneRule { scannable: true, scan_start_sec: 0, scan_end_sec: 1200 })])
    }
    fn ms(iso: &str) -> i64 { parse_iso(iso).unwrap() }
    fn ser(rows: &[Value]) -> Vec<Series> { series(parse(rows), &rules(), &HashMap::new()) }

    #[test]
    fn reads_a_full_row() {
        let r = &parse(&[row("a", "Created", "08:30", "10:00", 1)])[0];
        assert_eq!((r.start_time.as_str(), r.end_time.as_str()), ("08:30", "10:00"));
        assert_eq!((r.starts_at, r.ends_at), (ms("2026-12-15T07:30:00Z"), ms("2026-12-15T09:00:00Z")));
        assert_eq!((r.slot_id, r.zone_id, r.loc_id), (Some(801), Some(1), Some(70)));
        assert_eq!((r.zone_name.as_str(), r.loc_name.as_str(), r.seat.as_deref()), ("Tafel A", "Boekentoren", Some("12")));
        assert_eq!(r.created_at, Some(ms("2026-12-01T10:00:00Z")));
        assert!(r.buddies.is_empty(), "ik ben geen buddy van mezelf");
    }
    #[test]
    fn contiguous_vs_gap() {
        let s = ser(&[row("c", "Created", "13:00", "15:00", 1), row("a", "Created", "08:30", "10:00", 1), row("b", "Created", "10:00:00", "12:00:00", 1)]);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].blocks.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(s[0].key, "2026-12-15|70|08:30");
        assert_eq!(s[1].blocks.len(), 1);
        assert_eq!(s[1].key, "2026-12-15|70|13:00");
        // ander dag of andere locatie: nooit dezelfde reeks
        let mut other = row("d", "Created", "10:00", "11:00", 1);
        other["location"]["id"] = json!(71);
        other["zone"]["locationId"] = json!(71);
        assert_eq!(ser(&[row("a", "Created", "08:30", "10:00", 1), other]).len(), 2);
        let mut next_day = row("e", "Created", "10:00", "11:00", 1);
        next_day["day"] = json!("2026-12-16");
        assert_eq!(ser(&[row("a", "Created", "08:30", "10:00", 1), next_day]).len(), 2);
    }
    #[test]
    fn mixed_kinds_split_and_rejected_dropped() {
        let s = ser(&[row("a", "Created", "08:30", "10:00", 1), row("b", "Queued", "10:00", "12:00", 1), row("c", "Rejected", "12:00", "14:00", 1), row("d", "Absent", "14:00", "16:00", 1), row("e", "Pending", "16:00", "17:00", 1)]);
        assert_eq!(s.iter().map(|x| x.kind).collect::<Vec<_>>(), [Kind::Placed, Kind::Waiting, Kind::Missed, Kind::Waiting]);
        assert!(s.iter().all(|x| !x.blocks.iter().any(|b| b.id == "c")));
        assert_eq!(s[1].checkin, CheckIn::Unknown);
        assert_eq!(s[2].checkin, CheckIn::Unknown);
        assert!(!s[1].guardable && !s[2].guardable);
        // Queued + Pending die aansluiten: één reeks
        let w = ser(&[row("a", "Queued", "08:30", "10:00", 1), row("b", "Pending", "10:00", "12:00", 1)]);
        assert_eq!((w.len(), w[0].kind), (1, Kind::Waiting));
    }
    #[test]
    fn window_from_first_block_and_its_zone() {
        // eerste blok in zone 1 (30 min voor tot 30 min na), tweede in een zone zonder check-in: de regel van het eerste telt
        let s = ser(&[row("a", "Created", "08:30", "10:00", 1), row("b", "Created", "10:00", "12:00", 2)]);
        assert_eq!(s.len(), 1);
        let start = ms("2026-12-15T07:30:00Z");
        assert_eq!(s[0].checkin, CheckIn::Window { opens: start - 1_800_000, closes: start + 1_800_000 });
        assert!(!s[0].guardable, "een blok in een zone zonder check-in: niet vrijgeven");
        let one = ser(&[row("a", "Created", "08:30", "10:00", 3)]);
        assert_eq!(one[0].checkin, CheckIn::Window { opens: start, closes: start + 1_200_000 });
        assert!(one[0].guardable && one[0].anchor_sure);
    }
    #[test]
    fn unknown_zone() {
        let s = ser(&[row("a", "Created", "08:30", "10:00", 9)]);
        assert_eq!(s[0].checkin, CheckIn::Unknown);
        assert!(!s[0].guardable);
        // tweede blok in een onbekende zone: wel een venster (eerste blok telt), maar niet vrij te geven
        let t = ser(&[row("a", "Created", "08:30", "10:00", 1), row("b", "Created", "10:00", "12:00", 9)]);
        assert!(matches!(t[0].checkin, CheckIn::Window { .. }) && !t[0].guardable);
        // zonder zoneId en zonder zone: onbekend
        let mut bare = row("c", "Created", "08:30", "10:00", 1);
        bare.as_object_mut().unwrap().remove("zoneId");
        bare.as_object_mut().unwrap().remove("zone");
        assert_eq!(ser(&[bare])[0].checkin, CheckIn::Unknown);
    }
    #[test]
    fn zone_rule_only_from_real_data() {
        let z = |v: Value| api::Zone { id: 1, name: String::new(), seats: 0, active_from: String::new(), active_until: String::new(), reservable_from: String::new(), reservable_until: String::new(),
            scan_end_sec: v["end"].as_i64(), scannable: v["sc"].as_bool(), scan_start_sec: v["start"].as_i64() };
        assert_eq!(ZoneRule::from_zone(&z(json!({ "sc": true, "start": 0, "end": 1800 }))), Some(ZoneRule { scannable: true, scan_start_sec: 0, scan_end_sec: 1800 }));
        assert_eq!(ZoneRule::from_zone(&z(json!({ "sc": false }))).map(|r| r.scannable), Some(false));
        assert_eq!(ZoneRule::from_zone(&z(json!({ "start": 1800, "end": 1800 }))), None, "zonder isReservationScannable: onbekend");
        assert_eq!(ZoneRule::from_zone(&z(json!({ "sc": true, "start": 1800 }))), None, "check-in zonder einde: onbekend");
        assert_eq!(ZoneRule::from_zone(&z(json!({ "sc": true, "end": 1800 }))), None);
    }
    #[test]
    fn non_scannable() {
        let s = ser(&[row("a", "Created", "08:30", "10:00", 2)]);
        assert_eq!(s[0].checkin, CheckIn::NotNeeded);
        assert!(!s[0].guardable);
    }
    #[test]
    fn present_anywhere_means_done() {
        let s = ser(&[row("a", "Created", "08:30", "10:00", 1), row("b", "Present", "10:00", "12:00", 1), row("c", "Created", "12:00", "13:00", 1)]);
        assert_eq!((s.len(), s[0].checkin), (1, CheckIn::Done));
        assert!(!s[0].guardable);
    }
    #[test]
    fn late_created_moves_the_anchor() {
        let mut r = row("a", "Created", "08:30", "10:00", 1);
        r["createdAt"] = json!("2026-12-15T08:05:00Z"); // 09:05 in Brussel, na de start
        let s = ser(&[r, row("b", "Created", "10:00", "12:00", 1)]);
        let made = ms("2026-12-15T08:05:00Z");
        assert_eq!(s[0].anchor, made);
        assert_eq!(s[0].checkin, CheckIn::Window { opens: made - 1_800_000, closes: made + 1_800_000 });
        assert!(s[0].anchor_sure);
        // vroeg aangemaakt: de start telt
        assert_eq!(ser(&[row("a", "Created", "08:30", "10:00", 1)])[0].anchor, ms("2026-12-15T07:30:00Z"));
    }
    #[test]
    fn missing_created_at() {
        let mut r = row("a", "Created", "08:30", "10:00", 1);
        r.as_object_mut().unwrap().remove("createdAt");
        let start = ms("2026-12-15T07:30:00Z");
        // nooit gezien: het venster gaat van de start uit, maar het anker is niet zeker
        let s = series(parse(&[r.clone()]), &rules(), &HashMap::new());
        assert_eq!((s[0].anchor, s[0].anchor_sure), (start, false));
        assert!(s[0].guardable, "guardable zegt niets over het anker; daarvoor is anchor_sure");
        // gezien vóór de start: anker = start, en zeker
        let s = series(parse(&[r.clone()]), &rules(), &HashMap::from([("a".to_string(), start - 3_600_000)]));
        assert_eq!((s[0].anchor, s[0].anchor_sure), (start, true));
        // pas gezien na de start: anker = dat moment (nooit vroeger dan echt), niet zeker
        let late = start + 600_000;
        let s = series(parse(&[r]), &rules(), &HashMap::from([("a".to_string(), late)]));
        assert_eq!((s[0].anchor, s[0].anchor_sure), (late, false));
        assert_eq!(s[0].checkin, CheckIn::Window { opens: late - 1_800_000, closes: late + 1_800_000 });
        // het vroegst mogelijke einde gaat van de start uit (zo kan het echte venster ook sluiten)
        assert_eq!(s[0].earliest_closes, Some(start + 1_800_000));
        // met createdAt: gelijk aan het einde
        let s = ser(&[row("a", "Created", "08:30", "10:00", 1)]);
        assert_eq!(s[0].earliest_closes, Some(start + 1_800_000));
        assert_eq!(ser(&[row("a", "Created", "08:30", "10:00", 2)])[0].earliest_closes, None);
    }
    #[test]
    fn seconds_and_short_hours() {
        let r = &parse(&[row("a", "Created", "8:30:00", "10:00:59", 1)])[0];
        assert_eq!((r.start_time.as_str(), r.end_time.as_str()), ("08:30", "10:00"));
        assert_eq!(hm("24:00"), None);
        assert_eq!(hm("12"), None);
        assert_eq!(hm("12:5"), None);
    }
    #[test]
    fn midnight_end() {
        let r = &parse(&[row("a", "Created", "22:00", "00:00", 1)])[0];
        assert_eq!((r.starts_at, r.ends_at), (ms("2026-12-15T21:00:00Z"), ms("2026-12-15T23:00:00Z")));
        let s = ser(&[row("a", "Created", "20:00", "22:00", 1), row("b", "Created", "22:00", "00:00", 1)]);
        assert_eq!(s.len(), 1);
    }
    #[test]
    fn dst_days() {
        // laatste zondag van maart 2026 (29/3): na 02:00 zomertijd, UTC + 2
        let mut r = row("a", "Created", "08:00", "12:00", 1);
        r["day"] = json!("2026-03-29");
        let x = &parse(&[r])[0];
        assert_eq!((x.starts_at, x.ends_at), (ms("2026-03-29T06:00:00Z"), ms("2026-03-29T10:00:00Z")));
        // laatste zondag van oktober 2026 (25/10): na 03:00 wintertijd, UTC + 1
        let mut r = row("a", "Created", "08:00", "12:00", 1);
        r["day"] = json!("2026-10-25");
        let x = &parse(&[r])[0];
        assert_eq!((x.starts_at, x.ends_at), (ms("2026-10-25T07:00:00Z"), ms("2026-10-25T11:00:00Z")));
        // de avond ervoor tot middernacht: nog zomertijd
        let mut r = row("a", "Created", "22:00", "00:00", 1);
        r["day"] = json!("2026-10-24");
        let x = &parse(&[r])[0];
        assert_eq!((x.starts_at, x.ends_at), (ms("2026-10-24T20:00:00Z"), ms("2026-10-24T22:00:00Z")));
    }
    #[test]
    fn location_chain() {
        let strip = |mut r: Value| { let o = r.as_object_mut().unwrap(); o.remove("location"); o["zone"].as_object_mut().unwrap().remove("locationId"); r };
        // geen location, wel locationId
        let mut r = strip(row("a", "Created", "08:30", "10:00", 1));
        r["locationId"] = json!(72);
        assert_eq!(parse(&[r])[0].loc_id, Some(72));
        // alleen zone.locationId
        let mut r = row("a", "Created", "08:30", "10:00", 1);
        r.as_object_mut().unwrap().remove("location");
        r["zone"]["locationId"] = json!(74);
        assert_eq!(parse(&[r])[0].loc_id, Some(74));
        // alleen openingTime.locationId
        let mut r = strip(row("a", "Created", "08:30", "10:00", 1));
        r["openingTime"] = json!({ "id": 801, "locationId": 73 });
        assert_eq!(parse(&[r])[0].loc_id, Some(73));
        // niets: onbekend, en zo'n reeks is nooit vrij te geven
        let r = strip(row("a", "Created", "08:30", "10:00", 1));
        assert!(needs_hint(&r));
        let s = series(parse(&[r]), &rules(), &HashMap::new());
        assert_eq!((s[0].loc_id, s[0].key.as_str(), s[0].guardable), (None, "2026-12-15|?|08:30", false));
    }
    #[test]
    fn location_and_times_through_opening_times() {
        let mut r = row("a", "Created", "08:30", "10:00", 1);
        let o = r.as_object_mut().unwrap();
        o.remove("location");
        o["zone"].as_object_mut().unwrap().remove("locationId");
        o.remove("startTime");
        o.remove("endTime");
        assert!(needs_hint(&r));
        // zonder hints: geen uren → weg (en geteld, met dag; de locatie is ook niet gekend)
        let (v, n) = parse_rows(std::slice::from_ref(&r), ME, &Hints::default());
        assert_eq!((v.len(), n), (0, vec![Doubt { day: Some(D.into()), loc: None }]));
        let mut h = Hints::default();
        h.add(801, 70, D, "08:30:00", "10:00:00");
        let x = &parse_rows(std::slice::from_ref(&r), ME, &h).0[0];
        assert_eq!((x.loc_id, x.start_time.as_str(), x.end_time.as_str(), x.starts_at), (Some(70), "08:30", "10:00", ms("2026-12-15T07:30:00Z")));
        // een openingsblok op een andere dag telt niet
        let mut h = Hints::default();
        h.add(801, 70, "2026-12-16", "08:30", "10:00");
        assert_eq!(parse_rows(&[r.clone()], ME, &h).1.len(), 1);
        // uren uit het meegegeven openingTime
        r["openingTime"] = json!({ "id": 801, "day": D, "startTime": "09:00", "endTime": "11:00" });
        let x = &parse_rows(&[r], ME, &Hints::default()).0[0];
        assert_eq!((x.start_time.as_str(), x.loc_id), ("09:00", None));
    }
    #[test]
    fn unusable_rows_are_counted() {
        let mut no_id = row("a", "Created", "08:30", "10:00", 1);
        no_id.as_object_mut().unwrap().remove("id");
        let mut no_day = row("b", "Created", "08:30", "10:00", 1);
        no_day["day"] = json!("morgen");
        let (v, n) = parse_rows(&[no_id, no_day, row("c", "Created", "08:30", "10:00", 1)], ME, &Hints::default());
        assert_eq!((v.len(), n), (1, vec![Doubt { day: Some(D.into()), loc: Some(70) }, Doubt { day: None, loc: Some(70) }]));
    }
    #[test]
    fn unreadable_rows_make_the_day_unguardable() {
        let ok = || parse(&[row("b", "Created", "10:00", "12:00", 1)]);
        let s = |d: Vec<Doubt>| series_with(ok(), &d, &rules(), &HashMap::new()).remove(0);
        assert!(s(vec![]).guardable);
        // een onleesbare rij op die dag en locatie, op die dag zonder locatie, of zonder dag: niet bewaken
        for d in [Doubt { day: Some(D.into()), loc: Some(70) }, Doubt { day: Some(D.into()), loc: None }, Doubt { day: None, loc: None }] {
            let x = s(vec![d.clone()]);
            assert!(!x.guardable && matches!(x.checkin, CheckIn::Window { .. }), "{d:?}");
        }
        // een andere dag of een andere locatie: geen invloed
        assert!(s(vec![Doubt { day: Some("2026-12-16".into()), loc: None }]).guardable);
        assert!(s(vec![Doubt { day: Some(D.into()), loc: Some(71) }]).guardable);
        // een toestand die de app niet kent (bv. een nieuwe "Late"): die rij hoort bij geen reeks, en de dag is niet te bewaken
        let v = ser(&[row("a", "Late", "08:30", "10:00", 1), row("b", "Created", "10:00", "12:00", 1)]);
        assert_eq!(v.len(), 1);
        assert!(!v[0].guardable && v[0].blocks.len() == 1);
        let v = ser(&[row("a", "Late", "08:30", "09:00", 1), row("b", "Created", "13:00", "14:00", 1)]);
        assert!(!v[0].guardable, "ook zonder aan te sluiten: dezelfde dag en locatie");
        assert!(!unknown_state("Rejected") && unknown_state("Late") && unknown_state(""));
    }
    #[test]
    fn ended_present_first_block_keeps_the_series_checked_in() {
        // Ingecheckt in 08:30–10:00 (al voorbij), 10:00–12:00 nog Created. Om 10:20 gelezen: één reeks, ingecheckt.
        let s = ser(&[row("a", "Present", "08:30", "10:00", 1), row("b", "Created", "10:00", "12:00", 1)]);
        let at = ms("2026-12-15T09:20:00Z");
        let v: Vec<&Series> = s.iter().filter(|x| visible(x, at, D)).collect();
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].blocks.len(), v[0].checkin, v[0].guardable, v[0].key.as_str()), (2, CheckIn::Done, false, "2026-12-15|70|08:30"));
        // zonder het eerste blok (zoals vroeger, toen het al uit de lijst viel) zou de rest een eigen venster krijgen
        let alone = ser(&[row("b", "Created", "10:00", "12:00", 1)]);
        assert!(matches!(alone[0].checkin, CheckIn::Window { .. }) && alone[0].guardable);
        // een reeks waarvan elk blok meer dan 15 min voorbij is, valt weg; een gemiste van vandaag blijft
        let past = ser(&[row("a", "Created", "08:30", "10:00", 1)]);
        assert!(visible(&past[0], ms("2026-12-15T09:14:00Z"), D) && !visible(&past[0], ms("2026-12-15T09:15:00Z"), D));
        let missed = ser(&[row("a", "Absent", "08:30", "10:00", 1)]);
        assert!(visible(&missed[0], ms("2026-12-15T15:00:00Z"), D) && !visible(&missed[0], ms("2026-12-16T09:00:00Z"), "2026-12-16"));
    }
    #[test]
    fn a_row_before_the_first_block_blocks_releasing() {
        // Afwezig, in de wachtrij, afgewezen of ingecheckt ervoor: wat erna komt, is nooit vrij te geven.
        for st in ["Absent", "Pending", "Queued", "Rejected"] {
            let s = ser(&[row("a", st, "08:30", "10:00", 1), row("b", "Created", "10:00", "12:00", 1)]);
            let b = s.iter().find(|x| x.blocks[0].id == "b").unwrap();
            assert!(matches!(b.checkin, CheckIn::Window { .. }) && !b.guardable, "{st}");
        }
        // een rij die over de start heen loopt, of een rij zonder locatie die eindigt waar de reeks begint
        let s = ser(&[row("a", "Absent", "08:30", "10:30", 1), row("b", "Created", "10:00", "12:00", 1)]);
        assert!(!s.iter().find(|x| x.blocks[0].id == "b").unwrap().guardable);
        let mut nl = row("a", "Absent", "08:30", "10:00", 1);
        let o = nl.as_object_mut().unwrap();
        o.remove("location");
        o["zone"].as_object_mut().unwrap().remove("locationId");
        let s = ser(&[nl, row("b", "Created", "10:00", "12:00", 1)]);
        assert!(!s.iter().find(|x| x.blocks[0].id == "b").unwrap().guardable);
        // na een pauze, of op een andere locatie: geen invloed
        let s = ser(&[row("a", "Absent", "08:30", "09:30", 1), row("b", "Created", "10:00", "12:00", 1)]);
        assert!(s.iter().find(|x| x.blocks[0].id == "b").unwrap().guardable);
        let mut other = row("a", "Absent", "08:30", "10:00", 1);
        other["location"]["id"] = json!(71);
        other["zone"]["locationId"] = json!(71);
        let s = ser(&[other, row("b", "Created", "10:00", "12:00", 1)]);
        assert!(s.iter().find(|x| x.blocks[0].id == "b").unwrap().guardable);
    }
    #[test]
    fn buddies() {
        let mut r = row("a", "Created", "08:30", "10:00", 1);
        r["group"] = json!([{ "profileId": ME, "name": "Ik Zelf", "isRequester": true }, { "profileId": "f1", "name": "Jan", "isRequester": false }, { "name": "Piet" }]);
        let s = ser(&[r, row("b", "Created", "10:00", "12:00", 1)]);
        assert_eq!(s[0].buddies, ["Jan", "Piet"]);
        assert_eq!(s[0].blocks[1].buddies.len(), 0);
        assert!(matches!(s[0].checkin, CheckIn::Window { .. }) && !s[0].guardable, "met buddies: nooit zelf vrijgeven");
        // een buddy zonder naam (of met een lege) is nog altijd een buddy
        let mut r = row("a", "Created", "08:30", "10:00", 1);
        r["group"] = json!([{ "profileId": ME, "name": "Ik Zelf" }, { "profileId": "f2", "name": "" }, { "profileId": "f3" }, { "name": { "nl": " " } }]);
        let s = ser(&[r]);
        assert_eq!(s[0].buddies, ["iemand"]);
        assert!(!s[0].guardable);
    }
    #[test]
    fn first_block_without_check_in_but_a_later_one_with() {
        // eerste blok zonder check-in, het tweede met (of onbekend): niet "geen check-in nodig", maar onbekend
        for z in [1, 9] {
            let s = ser(&[row("a", "Created", "08:30", "10:00", 2), row("b", "Created", "10:00", "12:00", z)]);
            assert_eq!((s.len(), s[0].checkin, s[0].guardable), (1, CheckIn::Unknown, false), "zone {z}");
        }
        let s = ser(&[row("a", "Created", "08:30", "10:00", 2), row("b", "Created", "10:00", "12:00", 2)]);
        assert_eq!(s[0].checkin, CheckIn::NotNeeded);
    }
    #[test]
    fn json_shape() {
        let s = ser(&[row("a", "Created", "08:30", "10:00", 1)]);
        let v = serde_json::to_value(&s[0]).unwrap();
        assert_eq!(v["kind"], "placed");
        assert_eq!(v["checkin"]["kind"], "window");
        assert!(v["checkin"]["closes"].is_i64() && v["blocks"][0]["startsAt"].is_i64() && v["anchorSure"] == true);
    }
}
