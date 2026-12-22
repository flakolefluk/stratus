//! Laravel `schedule:list` parsing and 5-field UTC cron matching.
//!
//! Deploys capture `schedule:list` output to store deterministic wake times for
//! sleeping environments. The operator evaluates those cron expressions in UTC
//! without pulling a cron crate into the dependency-free domain crate.

#[derive(Debug, Clone, PartialEq, Eq)]
struct CronExpr {
    minute: Field,
    hour: Field,
    day_of_month: Field,
    month: Field,
    day_of_week: Field,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Field {
    values: Vec<u32>,
    wildcard: bool,
}

impl CronExpr {
    fn parse(expression: &str) -> Option<Self> {
        let fields = expression.split_whitespace().collect::<Vec<_>>();
        if fields.len() != 5 {
            return None;
        }
        Some(Self {
            minute: parse_field(fields[0], 0, 59, false)?,
            hour: parse_field(fields[1], 0, 23, false)?,
            day_of_month: parse_field(fields[2], 1, 31, false)?,
            month: parse_field(fields[3], 1, 12, false)?,
            day_of_week: parse_field(fields[4], 0, 7, true)?,
        })
    }

    fn next_after(&self, after_epoch_seconds: i64) -> Option<i64> {
        let start_minute = after_epoch_seconds.div_euclid(60).checked_add(1)?;
        let start_epoch = start_minute.checked_mul(60)?;
        let start_day = start_epoch.div_euclid(86_400);
        let mut hours = self.hour.values.clone();
        hours.sort_unstable();
        let mut minutes = self.minute.values.clone();
        minutes.sort_unstable();

        // Eight years covers the longest gap between February 29 occurrences.
        for offset in 0..=366 * 8 {
            let days = start_day.checked_add(offset)?;
            let (_, month, day) = civil_from_days(days);
            let day_of_week = (days + 4).rem_euclid(7) as u32;
            if !self.month.matches(month) || !day_matches(&self.day_of_month, &self.day_of_week, day, day_of_week) {
                continue;
            }
            for &hour in &hours {
                for &minute in &minutes {
                    let epoch = days
                        .checked_mul(86_400)?
                        .checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60)?;
                    if epoch >= start_epoch {
                        return Some(epoch);
                    }
                }
            }
        }
        None
    }

    fn matches(&self, epoch_seconds: i64) -> bool {
        let days = epoch_seconds.div_euclid(86_400);
        let seconds = epoch_seconds.rem_euclid(86_400);
        let minute = ((seconds % 3_600) / 60) as u32;
        let hour = (seconds / 3_600) as u32;
        let (year, month, day) = civil_from_days(days);
        let _ = year;
        let day_of_week = (days + 4).rem_euclid(7) as u32; // 1970-01-01 was Thursday.

        self.minute.matches(minute)
            && self.hour.matches(hour)
            && self.month.matches(month)
            && day_matches(&self.day_of_month, &self.day_of_week, day, day_of_week)
    }
}

impl Field {
    fn matches(&self, value: u32) -> bool {
        self.values.contains(&value)
    }
}

fn parse_field(raw: &str, min: u32, max: u32, sunday_is_seven: bool) -> Option<Field> {
    let wildcard = raw == "*";
    let mut values = Vec::new();
    for part in raw.split(',') {
        if part.is_empty() {
            return None;
        }
        let (base, step) = match part.split_once('/') {
            Some((base, step)) => {
                let step = step.parse::<u32>().ok().filter(|step| *step > 0)?;
                (base, step)
            }
            None => (part, 1),
        };
        let (start, end) = if base == "*" {
            (min, max)
        } else if let Some((start, end)) = base.split_once('-') {
            let start = start.parse::<u32>().ok()?;
            let end = end.parse::<u32>().ok()?;
            if start > end || start < min || end > max {
                return None;
            }
            (start, end)
        } else {
            let value = base.parse::<u32>().ok()?;
            if value < min || value > max {
                return None;
            }
            (value, value)
        };
        if start < min || end > max {
            return None;
        }
        let mut value = start;
        while value <= end {
            let normalized = if sunday_is_seven && value == 7 { 0 } else { value };
            if !values.contains(&normalized) {
                values.push(normalized);
            }
            value = value.checked_add(step)?;
        }
    }
    Some(Field { values, wildcard })
}

fn day_matches(day_of_month: &Field, day_of_week: &Field, day: u32, weekday: u32) -> bool {
    let dom = day_of_month.matches(day);
    let dow = day_of_week.matches(weekday);
    match (day_of_month.wildcard, day_of_week.wildcard) {
        (true, true) => true,
        (true, false) => dow,
        (false, true) => dom,
        (false, false) => dom || dow,
    }
}

/// Convert days since the Unix epoch into `(year, month, day)`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let month = month as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day as u32)
}

/// Whether `expression` is a supported 5-field cron expression.
pub fn valid_cron(expression: &str) -> bool {
    CronExpr::parse(expression).is_some()
}

/// Whether `expression` is due at `epoch_seconds` (UTC).
pub fn cron_matches(expression: &str, epoch_seconds: i64) -> bool {
    CronExpr::parse(expression).is_some_and(|cron| cron.matches(epoch_seconds))
}

/// Next minute strictly after `after_epoch_seconds` matching `expression` (UTC).
pub fn next_cron_occurrence(expression: &str, after_epoch_seconds: i64) -> Option<i64> {
    CronExpr::parse(expression).and_then(|cron| cron.next_after(after_epoch_seconds))
}

/// Format Unix seconds as an RFC 3339 UTC timestamp.
pub fn format_utc(epoch_seconds: i64) -> String {
    let days = epoch_seconds.div_euclid(86_400);
    let seconds = epoch_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds / 3_600;
    let minute = (seconds % 3_600) / 60;
    let second = seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Extract unique 5-field cron expressions from `schedule:list` output.
///
/// Laravel PHP prints a table (Laravel/Symfony rows); Laravel Go supports
/// `schedule:list --json` (an array of `{"expression": ...}` objects). Both
/// are accepted, with the text table as the fallback when JSON is absent or
/// malformed.
pub fn parse_schedule_list(output: &str) -> Vec<String> {
    let json = parse_schedule_list_json(output);
    if !json.is_empty() {
        return json;
    }
    parse_schedule_list_text(output)
}

fn parse_schedule_list_json(output: &str) -> Vec<String> {
    let mut expressions = Vec::new();
    let mut rest = output;
    while let Some(index) = rest.find("\"expression\"") {
        rest = &rest[index + "\"expression\"".len()..];
        let Some(after_colon) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        let Some(after_quote) = after_colon.trim_start().strip_prefix('"') else {
            continue;
        };
        let Some(end) = after_quote.find('"') else {
            continue;
        };
        let expression = &after_quote[..end];
        if !valid_cron(expression) {
            continue;
        }
        if expressions.len() >= 64 {
            return expressions;
        }
        if !expressions.iter().any(|existing| existing == expression) {
            expressions.push(expression.to_string());
        }
    }
    expressions
}

fn parse_schedule_list_text(output: &str) -> Vec<String> {
    let mut expressions = Vec::new();

    for line in output.lines() {
        let tokens = line
            .split_whitespace()
            .map(|token| token.trim_matches('|'))
            .filter(|token| !token.is_empty())
            .collect::<Vec<_>>();

        for window in tokens.windows(5) {
            if !window.iter().all(|token| {
                token
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '*' | '/' | ',' | '-'))
            }) {
                continue;
            }
            let expression = window.join(" ");
            if !valid_cron(&expression) {
                continue;
            }
            if expressions.len() >= 64 {
                return expressions;
            }
            if !expressions.contains(&expression) {
                expressions.push(expression);
            }
        }
    }

    expressions
}

#[cfg(test)]
mod tests {
    use super::{cron_matches, format_utc, next_cron_occurrence, parse_schedule_list, valid_cron};

    #[test]
    fn parses_laravel_table_and_plain_rows() {
        let output = "\
+----------------------+-------------+-----------------------+
| Task                 | Expression  | Next Due              |
+----------------------+-------------+-----------------------+
| App\\Jobs\\Nightly     | 0 3 * * *   | Next Due: 8 hours     |
| fixture:minute       | */15 * * * * | Next Due: 1 minute   |
+----------------------+-------------+-----------------------+
fixture nightly 0 3 * * * Next Due: 8 hours from now
";
        assert_eq!(
            parse_schedule_list(output),
            vec!["0 3 * * *".to_string(), "*/15 * * * *".to_string()]
        );
        assert_eq!(
            parse_schedule_list("fixture schedule: no scheduled commands\n"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn parses_go_schedule_list_json_with_warning_and_dedupes() {
        let output = "\
Cache store `memory` keeps its locks in one process, so `WithoutOverlapping` and `OnOneRunner` can't see the other runs of the scheduler. Set `CACHE_STORE=database`, or call `UseCache` with a shared store.
[
  {
    \"expression\": \"* * * * *\",
    \"command\": \"/usr/local/bin/app fixture:heartbeat\",
    \"description\": \"fixture:heartbeat\",
    \"next_due_date\": \"2026-12-22 14:45:00 +00:00\",
    \"next_due_date_human\": \"1 minute from now\",
    \"timezone\": \"UTC\",
    \"has_mutex\": false,
    \"repeat_seconds\": null,
    \"environments\": [],
    \"on_one_server\": false
  },
  {\"expression\": \"15 1 * * *\", \"command\": \"/usr/local/bin/app nightly\"},
  {\"expression\": \"* * * * *\", \"command\": \"/usr/local/bin/app other\"},
  {\"expression\": \"bad cron\", \"command\": \"ignored\"}
]
";
        assert_eq!(
            parse_schedule_list(output),
            vec!["* * * * *".to_string(), "15 1 * * *".to_string()]
        );
        assert_eq!(parse_schedule_list("[]\n"), Vec::<String>::new());
        assert_eq!(
            parse_schedule_list("{\"expression\": \"0 3 * * *\"}"),
            vec!["0 3 * * *".to_string()]
        );
    }

    #[test]
    fn validates_and_matches_utc_cron_expressions() {
        assert!(valid_cron("0 3 * * *"));
        assert!(valid_cron("*/15 9-17 * * 1-5"));
        assert!(!valid_cron("60 * * * *"));
        assert!(!valid_cron("* * *"));
        // 2026-12-17 03:00:00 UTC is a Thursday.
        let at_0300 = 1_797_476_400;
        assert!(cron_matches("0 3 * * *", at_0300));
        assert!(!cron_matches("0 4 * * *", at_0300));
        assert!(cron_matches("0 3 * * 4", at_0300));
        assert!(cron_matches("*/15 * * * *", 1_797_476_400 + 900));
        assert!(cron_matches("0 3 * * 7", 1_797_476_400 + 3 * 86_400));
    }

    #[test]
    fn computes_next_cron_occurrence_and_formats_utc() {
        // 2026-12-17 03:00:00 UTC is a Thursday.
        let at_0300 = 1_797_476_400;
        let before = at_0300 - 3_600;
        assert_eq!(next_cron_occurrence("0 3 * * *", before), Some(at_0300));
        assert_eq!(next_cron_occurrence("0 3 * * *", at_0300), Some(at_0300 + 86_400));
        assert_eq!(next_cron_occurrence("*/15 * * * *", at_0300), Some(at_0300 + 900));
        assert_eq!(next_cron_occurrence("0 3 * * 4", before), Some(at_0300));
        assert_eq!(next_cron_occurrence("30 4 1 1 *", at_0300), Some(1_798_777_800));
        assert_eq!(next_cron_occurrence("invalid", before), None);
        assert_eq!(format_utc(at_0300), "2026-12-17T03:00:00Z");
        assert_eq!(format_utc(before), "2026-12-17T02:00:00Z");
    }

    #[test]
    fn restricted_day_of_month_or_weekday_matches_either() {
        // 2026-12-17 03:00 UTC, Thursday (weekday 4), day 17.
        let at_0300 = 1_797_476_400;
        assert!(cron_matches("0 3 17 * 0", at_0300));
        assert!(cron_matches("0 3 * * 4", at_0300));
        assert!(!cron_matches("0 3 18 * 0", at_0300));
    }
}
