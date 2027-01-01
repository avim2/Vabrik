// When a timed task starts, as somebody writes it: "every weekday at 9", "tomorrow at 14:30", "every 2 hours", "on the 1st of every
// month at 8". One reader for the window, /schedule, a phone and the models' tool; what it understood is always shown before it counts.
// Times are the clock on the wall of this PC: at 9 stays at 9 when summer time begins (timed.rs keeps the tasks).
use crate::util::{local_time, LocalTime};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum When {
    Once(u64),
    /// on these days (Monday is the first bit) at this time
    Days { days: u8, at: (u8, u8) },
    /// on this day of each month; where a month is shorter, on its last
    Month { day: u8, at: (u8, u8) },
    /// every so many minutes; whole days may have a time
    Every { mins: u32, at: Option<(u8, u8)> },
    /// when this task of the project's board is done
    After(String),
}
/// the shortest time between two starts, in minutes
pub const CLOSEST: u32 = 15;
/// 366 days, in minutes
const LONGEST: u32 = 527_040;
const ALL: u8 = 0b111_1111;
const WORK: u8 = 0b001_1111;
const REST: u8 = 0b110_0000;
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const EXAMPLES: [&str; 5] = ["every day at 9", "every weekday at 9", "every Monday at 9", "every 2 hours", "tomorrow at 9"];

// ------------------------------------------------------------------------------------------------ the calendar

/// days since 1 January 1970
fn day_no(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
fn date(n: i64) -> (i64, i64, i64) {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}
/// 0 is Monday
fn weekday(n: i64) -> u8 {
    (n + 3).rem_euclid(7) as u8
}
fn last_day(y: i64, m: i64) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    day_no(ny, nm, 1) - day_no(y, m, 1)
}
fn mins(t: &LocalTime) -> i64 {
    day_no(t.year as i64, t.month as i64, t.day as i64) * 1440 + t.hour as i64 * 60 + t.minute as i64
}
fn day_of(ms: u64) -> i64 {
    let t = local_time(ms);
    day_no(t.year as i64, t.month as i64, t.day as i64)
}
/// the moment at which the clock on the wall shows this. (An hour that is left out in spring: the same time an hour on)
fn moment(day: i64, at: (u8, u8)) -> u64 {
    let want = day * 1440 + at.0 as i64 * 60 + at.1 as i64;
    let mut ms = want * 60_000;
    for _ in 0..3 {
        let off = want - mins(&local_time(ms.max(0) as u64));
        if off == 0 {
            break;
        }
        ms += off * 60_000;
    }
    ms.max(0) as u64
}

// ------------------------------------------------------------------------------------------------ the next start

impl When {
    /// the next start after this moment; `last`: when it began the last time. None: it has none any more, or waits for something else
    pub fn next(&self, after: u64, last: Option<u64>) -> Option<u64> {
        let today = day_of(after);
        match self {
            When::Once(t) => last.is_none().then_some(*t),
            When::Days { days, at } => (0..=8).map(|n| today + n).filter(|d| days & (1 << weekday(*d)) != 0).map(|d| moment(d, *at)).find(|t| *t > after),
            When::Month { day, at } => {
                let (y, m, _) = date(today);
                (0..=13)
                    .map(|n| (y + (m - 1 + n) / 12, (m - 1 + n) % 12 + 1))
                    .map(|(y, m)| moment(day_no(y, m, (*day as i64).min(last_day(y, m))), *at))
                    .find(|t| *t > after)
            }
            When::Every { mins, at: Some(at) } => {
                let step = (*mins as i64 / 1440).max(1);
                let first = last.map_or(today, |l| day_of(l) + step);
                (0..).map(|n| first + n * if last.is_some() { step } else { 1 }).map(|d| moment(d, *at)).find(|t| *t > after)
            }
            When::Every { mins, at: None } => {
                let step = *mins as u64 * 60_000;
                let from = last.unwrap_or(after).min(after);
                Some(from + ((after - from) / step + 1) * step)
            }
            When::After(_) => None,
        }
    }
    /// what is wrong with it, for somebody who wants to plan it now
    pub fn wrong(&self, now: u64) -> Option<String> {
        match self {
            When::Once(t) if *t <= now => Some("That moment is over.".into()),
            When::Every { mins, .. } if *mins < CLOSEST => Some(format!("At most every {} minutes.", CLOSEST)),
            When::Days { days, .. } if days & ALL == 0 => Some("Name at least one day.".into()),
            _ => None,
        }
    }
    pub fn again(&self) -> bool {
        !matches!(self, When::Once(_) | When::After(_))
    }
    /// in words: "Every weekday at 9:00"
    pub fn say(&self, now: u64) -> String {
        let time = |at: &(u8, u8)| format!("{}:{:02}", at.0, at.1);
        match self {
            When::Once(t) => format!("Once, {}", near(*t, now)),
            When::Days { days, at } => {
                let d = match days & ALL {
                    ALL => "day".into(),
                    WORK => "weekday".into(),
                    REST => "Saturday and Sunday".into(),
                    d => {
                        let l: Vec<&str> = (0..7).filter(|i| d & (1 << i) != 0).map(|i| DAYS[i]).collect();
                        match l.split_last() {
                            Some((z, r)) if !r.is_empty() => format!("{} and {}", r.join(", "), z),
                            _ => l.concat(),
                        }
                    }
                };
                format!("Every {} at {}", d, time(at))
            }
            When::Month { day: 31, at } => format!("On the last day of every month at {}", time(at)),
            When::Month { day, at } => format!("On day {} of every month at {}", day, time(at)),
            When::Every { mins, at } => {
                let (n, unit) = if mins % 10_080 == 0 { (mins / 10_080, "week") } else if mins % 1440 == 0 { (mins / 1440, "day") } else if mins % 60 == 0 { (mins / 60, "hour") } else { (*mins, "minute") };
                let s = if n == 1 { format!("Every {}", unit) } else { format!("Every {} {}s", n, unit) };
                at.as_ref().map_or(s.clone(), |a| format!("{} at {}", s, time(a)))
            }
            When::After(t) => format!("When task {} is done", t),
        }
    }
    pub fn to_json(&self) -> Value {
        match self {
            When::Once(t) => json!({"once": t}),
            When::Days { days, at } => json!({"days": days, "at": [at.0, at.1]}),
            When::Month { day, at } => json!({"month": day, "at": [at.0, at.1]}),
            When::Every { mins, at } => json!({"every": mins, "at": at.map(|a| [a.0, a.1])}),
            When::After(t) => json!({"after": t}),
        }
    }
    pub fn from_json(v: &Value) -> Option<When> {
        let n = |k: &str| v[k].as_u64();
        let at = || Some((v["at"][0].as_u64().filter(|h| *h < 24)? as u8, v["at"][1].as_u64().filter(|m| *m < 60)? as u8));
        if let Some(t) = n("once") {
            return Some(When::Once(t));
        }
        if let Some(d) = n("days") {
            return Some(When::Days { days: (d as u8 & ALL).max(0), at: at()? }).filter(|_| d as u8 & ALL != 0);
        }
        if let Some(d) = n("month") {
            return Some(When::Month { day: d.clamp(1, 31) as u8, at: at()? });
        }
        if let Some(m) = n("every") {
            return Some(When::Every { mins: m.clamp(CLOSEST as u64, LONGEST as u64) as u32, at: at() });
        }
        v["after"].as_str().map(|t| When::After(t.into()))
    }
}
/// a moment beside now: "today at 9:00", "tomorrow at 9:00", "Tuesday at 9:00", "5 January at 9:00"
pub fn near(ms: u64, now: u64) -> String {
    let (d, t) = (day_of(ms), local_time(ms));
    let time = format!("{}:{:02}", t.hour, t.minute);
    match d - day_of(now) {
        0 => format!("today at {}", time),
        1 => format!("tomorrow at {}", time),
        -1 => format!("yesterday at {}", time),
        2..=6 => format!("{} at {}", DAYS[weekday(d) as usize], time),
        _ if t.year == local_time(now).year => format!("{} {} at {}", t.day, MONTHS[t.month as usize - 1], time),
        _ => format!("{} {} {} at {}", t.day, MONTHS[t.month as usize - 1], t.year, time),
    }
}

// ------------------------------------------------------------------------------------------------ the reader

const HOW: &str = "Write it like this: every weekday at 9, every Monday at 14:30, every 2 hours, on the 1st of every month at 8, or tomorrow at 9.";

fn number(w: &str) -> Option<u32> {
    const WORDS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    if w == "a" || w == "an" {
        return Some(1);
    }
    w.parse().ok().or_else(|| WORDS.iter().position(|x| *x == w).map(|n| n as u32))
}
/// "9", "9:30", "9.30", "9am", "14h"; with "am" or "pm" behind it as a word of its own
fn clock(w: &str, half: Option<&str>) -> Option<(u8, u8)> {
    let (w, half) = match w.strip_suffix("am").or(w.strip_suffix("a.m.")).map(|x| (x, "am")).or(w.strip_suffix("pm").or(w.strip_suffix("p.m.")).map(|x| (x, "pm"))) {
        Some((x, h)) => (x, Some(h)),
        None => (w.strip_suffix('h').unwrap_or(w), half),
    };
    let (h, m) = w.split_once([':', '.']).unwrap_or((w, "0"));
    if h.is_empty() || h.len() > 2 || m.len() > 2 || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) || w.contains([':', '.']) && m.len() != 2 {
        return None;
    }
    let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
    let h = match half {
        Some(_) if h == 0 || h > 12 => return None,
        Some("pm") => h % 12 + 12,
        Some(_) => h % 12,
        None => h,
    };
    (h < 24 && m < 60).then_some((h, m))
}
fn named(l: &[&str], w: &str) -> Option<usize> {
    let w = w.trim_end_matches('.');
    l.iter().position(|d| { let d = d.to_lowercase(); d == w || w.len() >= 3 && w.len() <= 5 && d.starts_with(w) })
}
/// "1st", "15th"
fn ordinal(w: &str) -> Option<u8> {
    ["st", "nd", "rd", "th"].iter().find_map(|e| w.strip_suffix(e)).and_then(|n| n.parse().ok()).filter(|n| (1..=31).contains(n))
}

/// what somebody wrote, as a time
pub fn read(text: &str, now: u64) -> Result<When, String> {
    let low = text.trim().trim_end_matches(['.', ':']).to_lowercase().replace(',', " ");
    let w: Vec<&str> = low.split_whitespace().collect();
    if w.is_empty() {
        return Err(HOW.into());
    }
    let lost = |x: &str| Err(format!("\"{}\" is not clear as a time. {}", x, HOW));
    if let [("after" | "when"), "task" | "card", id] | [("after" | "when"), id] | [("after" | "when"), id, "is", "done" | "finished"] | [("after" | "when"), "task" | "card", id, "is", "done" | "finished"] = &w[..] {
        // (as the board numbers them: t-12)
        let n = id.trim_start_matches(['t', '-', '#']);
        if let (true, Ok(n)) = (id.len() - n.len() <= 2, n.parse::<u32>()) {
            return Ok(When::After(format!("t-{}", n)));
        }
    }
    let (mut every, mut inn, mut at, mut days, mut step, mut span, mut date_at, mut mday, mut month) = (false, false, None::<(u8, u8)>, 0u8, None::<u32>, None::<u32>, None::<i64>, None::<u8>, false);
    let (mut part, mut halved) = (None::<(u8, u8)>, false);
    let (today, year) = (day_of(now), local_time(now).year as i64);
    let mut i = 0;
    while i < w.len() {
        let x = w[i];
        let after = w.get(i + 1).copied();
        i += 1;
        match x {
            "every" | "each" => every = true,
            "in" if after.is_some_and(|a| number(a).is_some()) => inn = true,
            "at" | "on" | "in" | "the" | "of" | "and" | "day" | "once" | "&" | "from" | "o'clock" if x != "day" || !every && mday.is_some() => {}
            "hourly" => (every, step) = (true, Some(60)),
            "daily" | "nightly" => {
                (every, days) = (true, ALL);
                if x == "nightly" { part = Some((22, 0)) }
            }
            "weekly" => every = true,
            "monthly" | "month" | "months" => (every, month) = (true, true),
            "day" | "days" if every => days = ALL,
            "hour" if every => step = Some(60),
            "minute" if every => step = Some(1),
            "week" if every => step = step.or(Some(10_080)),
            "weekday" | "weekdays" | "workday" | "workdays" => (every, days) = (true, days | WORK),
            "weekend" | "weekends" => (every, days) = (true, days | REST),
            "today" => date_at = Some(today),
            "tomorrow" => date_at = Some(today + 1),
            "tonight" => (date_at, part) = (Some(today), Some((20, 0))),
            "morning" | "mornings" => part = Some((9, 0)),
            "noon" | "midday" => at = Some((12, 0)),
            "midnight" => at = Some((0, 0)),
            "afternoon" | "afternoons" => part = Some((14, 0)),
            "evening" | "evenings" => part = Some((18, 0)),
            "night" | "nights" => part = Some((22, 0)),
            "last" if after == Some("day") => {
                mday = Some(31);
                i += 1;
            }
            _ => {
                let before = i.checked_sub(2).and_then(|k| w.get(k)).copied();
                // a day of the week; "mondays" is every one of them
                if let Some(d) = named(&DAYS, x).or_else(|| named(&DAYS, x.strip_suffix('s').unwrap_or("-"))) {
                    days |= 1 << d;
                    every |= named(&DAYS, x).is_none();
                    continue;
                }
                // 2027-01-05
                let iso: Vec<i64> = x.split('-').filter_map(|n| n.parse().ok()).collect();
                if let [y, m, d] = iso[..] {
                    if !(2000..2200).contains(&y) || !(1..=12).contains(&m) || !(1..=last_day(y, m)).contains(&d) {
                        return lost(x);
                    }
                    date_at = Some(day_no(y, m, d));
                    continue;
                }
                // "5 january", "january 5th", with or without a year
                let month_day = |m: usize, d: &str, y: Option<&str>| {
                    let d = ordinal(d).or_else(|| d.parse::<u8>().ok()).filter(|d| *d >= 1)? as i64;
                    let y = y.and_then(|y| y.parse::<i64>().ok()).filter(|y| (2000..2200).contains(y));
                    let on = |y: i64| (d <= last_day(y, m as i64 + 1)).then(|| day_no(y, m as i64 + 1, d));
                    let n = on(y.unwrap_or(year))?;
                    Some((if y.is_none() && n < today { on(year + 1)? } else { n }, y.is_some()))
                };
                let (m, d, y) = match (named(&MONTHS, x), after.and_then(|a| named(&MONTHS, a))) {
                    (Some(m), _) => (Some(m), after, w.get(i + 1).copied()),
                    (None, Some(m)) => (Some(m), Some(x), w.get(i + 1).copied()),
                    _ => (None, None, None),
                };
                if let (Some(m), Some(d)) = (m, d) {
                    let Some((n, with_year)) = month_day(m, d, y) else { return lost(&format!("{} {}", x, after.unwrap_or(""))) };
                    date_at = Some(n);
                    i += 1 + usize::from(with_year);
                    continue;
                }
                if let Some(d) = ordinal(x) {
                    mday = Some(d);
                    continue;
                }
                // "2 hours", "30 min"
                let unit = |u: &str| match u.trim_end_matches('.') {
                    "min" | "mins" | "minute" | "minutes" => Some(1),
                    "h" | "hr" | "hrs" | "hour" | "hours" => Some(60),
                    "day" | "days" => Some(1440),
                    "week" | "weeks" => Some(10_080),
                    _ => None,
                };
                if let (Some(n), Some(u)) = (number(x), after.and_then(unit)) {
                    if n == 0 || n > 10_000 {
                        return lost(x);
                    }
                    if !inn && n * u > LONGEST {
                        return Err("The longest is every 366 days.".into());
                    }
                    if inn { span = Some(n * u) } else { step = Some(n * u) }
                    i += 1;
                    continue;
                }
                // (on day 5 of every month)
                if before == Some("day") && !every && let Ok(d @ 1..=31) = x.parse::<u8>() {
                    mday = Some(d);
                    continue;
                }
                let half = after.filter(|a| matches!(a.trim_end_matches('.'), "am" | "pm" | "a.m" | "p.m")).map(|a| if a.starts_with('a') { "am" } else { "pm" });
                match clock(x, half) {
                    Some(t) if at.is_none() => {
                        at = Some(t);
                        halved = half.is_some() || x.ends_with('m') || x.ends_with("m.");
                        i += usize::from(half.is_some());
                    }
                    Some(_) => return Err("One time for each task, please. Make a second one for the other.".into()),
                    None => return lost(x),
                }
            }
        }
    }
    // "at 8 in the evening"; the night goes on after twelve ("nightly at 3")
    let time = match (at, part) {
        (Some(t), Some(_)) if halved => Some(t),
        (Some((h, m)), Some((p, _))) if p >= 20 && (h < 6 || h == 12) => {
            // (tonight at 1 is tomorrow by the calendar)
            date_at = date_at.map(|d| if p == 20 { d + 1 } else { d });
            Some((h % 12, m))
        }
        (Some((h, m)), Some((p, _))) if h < 12 && p >= 14 => Some((h + 12, m)),
        (a, p) => a.or(p),
    };
    if let Some(n) = span {
        return if every || time.is_some() || date_at.is_some() { lost(text.trim()) } else { Ok(When::Once(now + n as u64 * 60_000)) };
    }
    let r = if mday.is_some() || month {
        if date_at.is_some() || days != 0 || step.is_some() {
            return lost(text.trim());
        }
        if !month && !every {
            // "on the 5th at 9": the next one
            let d = When::Month { day: mday.unwrap_or(1), at: time.unwrap_or((9, 0)) };
            return d.next(now, None).map(When::Once).ok_or(HOW.into());
        }
        When::Month { day: mday.unwrap_or(1), at: time.unwrap_or((9, 0)) }
    } else if let Some(s) = step {
        if !every || date_at.is_some() || days != 0 {
            return lost(text.trim());
        }
        match time {
            Some(_) if s % 1440 != 0 => return Err("A task that runs every few hours or minutes has no fixed time. Leave the time out.".into()),
            Some(at) if s == 1440 => When::Days { days: ALL, at },
            t => When::Every { mins: s, at: t },
        }
    } else if let Some(d) = date_at {
        if every || days != 0 {
            return lost(text.trim());
        }
        let Some(t) = time else { return Err("At what time? Add it, such as: at 9.".into()) };
        When::Once(moment(d, t))
    } else if days != 0 {
        // (somebody who writes "every day" alone sees at once that it became 9:00)
        let Some(at) = time.or((days == ALL).then_some((9, 0))) else { return Err("At what time? Add it, such as: at 9.".into()) };
        let d = When::Days { days, at };
        if every { d } else { return d.next(now, None).map(When::Once).ok_or(HOW.into()) }
    } else if every {
        // ("every morning")
        let Some(at) = part.or(at.filter(|_| w.len() == 2)) else { return lost(text.trim()) };
        When::Days { days: ALL, at: time.unwrap_or(at) }
    } else {
        // "at 17:00": today, or tomorrow when that is over
        let Some(at) = time else { return lost(text.trim()) };
        return (When::Days { days: ALL, at }).next(now, None).map(When::Once).ok_or(HOW.into());
    };
    match r.wrong(now) {
        Some(e) => Err(e),
        None => Ok(r),
    }
}
/// "every weekday at 9: look through the new bugs" as the time and the task. The colon of 14:30 is none
pub fn split(text: &str) -> Option<(&str, &str)> {
    let at = text.char_indices().find(|(i, c)| *c == '\n' || *c == ':' && text[i + 1..].chars().next().is_none_or(char::is_whitespace)).map(|x| x.0)?;
    let (a, b) = (text[..at].trim(), text[at + 1..].trim());
    (!a.is_empty() && !b.is_empty()).then_some((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::now_ms;

    /// Tuesday 29 December 2026, 10:00 on the wall
    fn now() -> u64 {
        moment(day_no(2026, 12, 29), (10, 0))
    }
    #[test]
    fn the_calendar() {
        assert_eq!((day_no(1970, 1, 1), date(0), weekday(0)), (0, (1970, 1, 1), 3));
        for n in -1000..40_000 {
            let (y, m, d) = date(n);
            assert!(day_no(y, m, d) == n && (1..=last_day(y, m)).contains(&d));
        }
        assert_eq!((last_day(2028, 2), last_day(2027, 2), last_day(2026, 12), weekday(day_no(2026, 12, 29))), (29, 28, 31, 1));
        // every morning at 9 is at 9, summer and winter; the hour that does not exist comes to the one beside it
        for d in 0..800 {
            let d = day_no(2026, 12, 29) + d;
            let t = local_time(moment(d, (9, 0)));
            assert_eq!((day_no(t.year as i64, t.month as i64, t.day as i64), t.hour, t.minute), (d, 9, 0));
            let t = local_time(moment(d, (2, 30)));
            assert!((1..=3).contains(&t.hour) && t.minute == 30, "{:?}", t);
        }
    }
    #[test]
    fn times_as_people_write_them() {
        let n = now();
        let say = |t: &str| read(t, n).map(|w| w.say(n));
        for (t, want) in [
            ("every day at 9", "Every day at 9:00"),
            ("daily at 18:30", "Every day at 18:30"),
            ("every weekday at 9", "Every weekday at 9:00"),
            ("Every Monday at 9am.", "Every Monday at 9:00"),
            ("mondays and thursdays at 7 pm", "Every Monday and Thursday at 19:00"),
            ("every mon, wed and fri at 8:15", "Every Monday, Wednesday and Friday at 8:15"),
            ("every weekend at noon", "Every Saturday and Sunday at 12:00"),
            ("every morning", "Every day at 9:00"),
            ("every day at 8 in the evening", "Every day at 20:00"),
            ("every 2 hours", "Every 2 hours"),
            ("every hour", "Every hour"),
            ("hourly", "Every hour"),
            ("every 30 minutes", "Every 30 minutes"),
            ("every two days at 9", "Every 2 days at 9:00"),
            ("nightly at 3", "Every day at 3:00"),
            ("every night at 3am", "Every day at 3:00"),
            ("every night at 12", "Every day at 0:00"),
            ("every night at 11", "Every day at 23:00"),
            ("tonight at 1", "Once, tomorrow at 1:00"),
            ("thurs at 9", "Once, Thursday at 9:00"),
            ("every day", "Every day at 9:00"),
            ("every 2 weeks", "Every 2 weeks"),
            ("on the 1st of every month at 8", "On day 1 of every month at 8:00"),
            ("monthly", "On day 1 of every month at 9:00"),
            ("every month on the 15th at 10", "On day 15 of every month at 10:00"),
            ("the last day of every month at 17:00", "On the last day of every month at 17:00"),
            ("tomorrow at 9", "Once, tomorrow at 9:00"),
            ("today at 17:00", "Once, today at 17:00"),
            ("tonight", "Once, today at 20:00"),
            ("at 9", "Once, tomorrow at 9:00"),
            ("at 14.30", "Once, today at 14:30"),
            ("in 20 minutes", "Once, today at 10:20"),
            ("in an hour", "Once, today at 11:00"),
            ("friday at 9", "Once, Friday at 9:00"),
            ("on 5 January at 10", "Once, 5 January 2027 at 10:00"),
            ("jan 5th 2027 at 10", "Once, 5 January 2027 at 10:00"),
            ("2027-02-28 at 10", "Once, 28 February 2027 at 10:00"),
            ("on the 31st at 9", "Once, Thursday at 9:00"),
            ("after task t-12", "When task t-12 is done"),
            ("after task T12", "When task t-12 is done"),
            ("after t3 is done", "When task t-3 is done"),
            ("every noon", "Every day at 12:00"),
            ("every evening at 7", "Every day at 19:00"),
            ("when task t3 is done", "When task t-3 is done"),
        ] {
            assert_eq!(say(t).as_deref(), Ok(want), "{t}");
        }
        for (t, why) in [("", "Write it"), ("soon", "\"soon\""), ("every 5 minutes", "At most every 15"), ("today at 9", "is over"), ("tomorrow", "At what time"), ("every monday", "At what time"), ("every 2 hours at 9", "no fixed time"),
            ("every", "not clear"), ("every day at 9 and 17:00", "One time"), ("at 25", "\"25\""), ("30 february at 9", "february"), ("every day tomorrow at 9", "not clear"), ("2027-13-01 at 9", "2027-13-01")] {
            let e = say(t).expect_err(t);
            assert!(e.contains(why), "{t}: {e}");
        }
    }
    #[test]
    fn the_next_start() {
        let n = now();
        let w = |t: &str| read(t, n).unwrap();
        let next = |t: &str, last| w(t).next(n, last).map(|x| near(x, n)).unwrap_or_default();
        assert_eq!(next("every weekday at 9", None), "tomorrow at 9:00");
        assert_eq!(next("every weekday at 11", None), "today at 11:00");
        assert_eq!(next("every tuesday at 9", None), "5 January 2027 at 9:00");
        assert_eq!(next("every 2 hours", None), "today at 12:00");
        assert_eq!(next("every 2 hours", Some(n - 90 * 60_000)), "today at 10:30");
        // (it was off for a day: the next one of its row, and not all that were missed)
        assert_eq!(next("every 2 hours", Some(n - 25 * 3_600_000)), "today at 11:00");
        assert_eq!(next("every 2 days at 9", Some(moment(day_no(2026, 12, 28), (9, 0)))), "tomorrow at 9:00");
        assert_eq!(next("every 2 days at 11", None), "today at 11:00");
        assert_eq!(next("every month on the 31st at 9", None), "Thursday at 9:00");
        assert_eq!(When::Month { day: 31, at: (9, 0) }.next(moment(day_no(2027, 2, 1), (0, 0)), None).map(|x| near(x, n)).unwrap(), "28 February 2027 at 9:00");
        assert_eq!((w("tomorrow at 9").next(n, Some(n)), w("after task T1").next(n, None)), (None, None));
        // always later than now, whatever the hour
        for t in ["every day at 9", "every weekday at 23:59", "every 45 minutes", "monthly", "every 3 days at 0:00"] {
            let w = w(t);
            let mut at = now_ms();
            for _ in 0..200 {
                let x = w.next(at, Some(at)).unwrap();
                assert!(x > at, "{t}");
                at = x;
            }
        }
    }
    #[test]
    fn kept_and_read_again() {
        let n = now();
        for t in ["every weekday at 9", "every 2 hours", "every 2 days at 9", "monthly", "tomorrow at 9", "after task t-4"] {
            let w = read(t, n).unwrap();
            assert_eq!(When::from_json(&w.to_json()), Some(w));
        }
        assert_eq!((When::from_json(&json!({"days": 0, "at": [9, 0]})), When::from_json(&json!({"days": 3, "at": [25, 0]})), When::from_json(&json!({}))), (None, None, None));
        assert_eq!(When::from_json(&json!({"every": 1})), Some(When::Every { mins: CLOSEST, at: None }));
        assert_eq!(split("every day at 14:30: look at: this"), Some(("every day at 14:30", "look at: this")));
        assert_eq!(split("every day at 9\nlook"), Some(("every day at 9", "look")));
        assert_eq!((split("every day at 14:30"), split(": x"), split("tomorrow at 9:")), (None, None, None));
    }
    #[test]
    fn too_long_is_said() {
        assert!(read("every 400 days", now()).unwrap_err().contains("366 days") && read("every 366 days", now()).is_ok());
    }
}
