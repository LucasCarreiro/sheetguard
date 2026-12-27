use super::problem::describe_column_problem;
use crate::compare::{
    Change, ColumnDrift, Described, Drift, Limit, Movement, Pair, Share, Side, Summary, ValueShares,
};
use crate::wording::{counted, grouped, printable};

#[derive(Debug, Clone)]
pub struct Group<'a> {
    pub heading: String,
    pub column: Option<&'a ColumnDrift>,
    pub notes: Vec<Note<'a>>,
}

#[derive(Debug, Clone)]
pub struct Note<'a> {
    pub rule: &'static str,
    pub message: String,
    pub values: Option<&'a ValueShares>,
    pub sides: Option<Pair<String>>,
}

pub fn groups(drift: &Drift) -> Vec<Group<'_>> {
    let file = Group {
        heading: "rows".to_owned(),
        column: None,
        notes: drift
            .changes
            .iter()
            .map(|change| note(change, None))
            .collect(),
    };
    let columns = drift.columns.iter().map(|column| {
        let sides = &column.summaries;
        let summary = sides.current.as_ref().or(sides.previous.as_ref());
        let name = printable(&column.name);
        Group {
            heading: match summary {
                Some(summary) => format!("{name} (column {})", summary.position),
                None => name,
            },
            column: Some(column),
            notes: column
                .changes
                .iter()
                .map(|change| note(change, Some(column)))
                .collect(),
        }
    });
    std::iter::once(file).chain(columns).collect()
}

fn note<'a>(change: &'a Change, column: Option<&ColumnDrift>) -> Note<'a> {
    let plain = |rule, message| Note {
        rule,
        message,
        values: None,
        sides: None,
    };
    let with_sides = |rule, message| Note {
        sides: column.map(described_sides),
        ..plain(rule, message)
    };
    let with_values = |rule, message, values| Note {
        values: Some(values),
        ..plain(rule, message)
    };
    match change {
        Change::Rows(rows) => plain("rows", describe_rows(*rows)),
        Change::SameRows => plain(
            "same-rows",
            "the same rows as before, the file may have been sent twice".to_owned(),
        ),
        Change::NotIn { file, problem } => {
            let file = match file {
                Side::Previous => "previous",
                Side::Current => "current",
            };
            let problem = describe_column_problem(problem);
            plain(
                "column",
                format!("cannot be compared: in the {file} file, {problem}"),
            )
        }
        Change::Empty(shares) => plain("empty", describe_share("empty", *shares)),
        Change::Unreadable(shares) => plain("unreadable", describe_share("unreadable", *shares)),
        Change::Gone(values) => {
            let message = describe_list("no longer there", values, values.total.previous);
            with_values("gone-values", message, values)
        }
        Change::New(values) => {
            let message = describe_list("not seen before", values, values.total.current);
            with_values("new-values", message, values)
        }
        Change::Divided { moved, values } => {
            let message = format!("different mix: {} of the values moved", percent(*moved));
            with_values("mix", message, values)
        }
        Change::Moved(movement) => {
            let rule = if movement.is_length {
                "length"
            } else {
                "distribution"
            };
            with_sides(rule, describe_movement(movement))
        }
        Change::Period(days) => with_sides("period", describe_period(*days)),
    }
}

fn describe_rows(rows: Pair<u64>) -> String {
    let [before, now] = [rows.previous, rows.current].map(grouped);
    if rows.previous == 0 {
        return format!("{now} rows, there were none before");
    }
    let change = rows.previous.abs_diff(rows.current) as f64 / rows.previous as f64;
    let direction = if rows.current > rows.previous {
        "more"
    } else {
        "fewer"
    };
    format!(
        "{} {direction} rows: {before} before, {now} now",
        percent(change)
    )
}

fn describe_share(state: &str, shares: Pair<Share>) -> String {
    let direction = if shares.current.fraction() > shares.previous.fraction() {
        "more"
    } else {
        "less"
    };
    let [before, now] = [shares.previous, shares.current].map(describe_part);
    format!("{state} {direction} often: {before} of the cells before, {now} now")
}

fn describe_list(state: &str, values: &ValueShares, share: Share) -> String {
    let counted = counted(values.count as u64, "value", "values");
    if values.count == 1 {
        format!("{state}: {counted}")
    } else {
        let part = describe_part(share);
        format!("{state}: {counted}, together {part} of the column")
    }
}

fn describe_movement(movement: &Movement) -> String {
    let is_up = movement.shares.current.fraction() < movement.shares.previous.fraction();
    let direction = match (movement.is_length, is_up) {
        (true, true) => "longer",
        (true, false) => "shorter",
        (false, true) => "higher",
        (false, false) => "lower",
    };
    let limit = match &movement.limit {
        Limit::Below(limit) => format!("below {limit}"),
        Limit::UpTo(limit) => format!("up to {limit}"),
    };
    let unit = if movement.is_length {
        " characters"
    } else {
        ""
    };
    let [before, now] = [movement.shares.previous, movement.shares.current].map(describe_part);
    format!("{direction} than before: {before} were {limit}{unit}, {now} are now")
}

fn describe_period(days: Pair<u64>) -> String {
    let [before, now] = [days.previous, days.current].map(|days| counted(days, "day", "days"));
    format!("another period: {before} before, {now} now")
}

fn described_sides(column: &ColumnDrift) -> Pair<String> {
    let described = |summary: &Option<Summary>| {
        summary
            .as_ref()
            .map_or_else(String::new, |summary| describe_values(&summary.values))
    };
    Pair {
        previous: described(&column.summaries.previous),
        current: described(&column.summaries.current),
    }
}

pub fn describe_values(values: &Described) -> String {
    match values {
        Described::Nothing => "no values".to_owned(),
        Described::Text {
            different,
            median_length,
        } => {
            let different = different.map_or_else(|| "many different values".to_owned(), variety);
            format!("{different}, median length {median_length}")
        }
        Described::Numbers {
            different,
            min,
            median,
            mean,
            max,
        } => {
            let mut text = format!("{min} to {max}, median {median}");
            if let Some(mean) = mean {
                text.push_str(&format!(", mean {mean}"));
            }
            if let Some(different) = different {
                text.push_str(&format!(", {}", variety(*different)));
            }
            text
        }
        Described::Period { first, last } => format!("{first} to {last}"),
    }
}

fn variety(count: usize) -> String {
    counted(count as u64, "different value", "different values")
}

pub fn describe_part(share: Share) -> String {
    if share.count == 0 {
        "none".to_owned()
    } else if share.count == share.of {
        "all".to_owned()
    } else {
        percent(share.fraction())
    }
}

fn percent(fraction: f64) -> String {
    let percentage = fraction * 100.0;
    if percentage < 0.05 {
        "under 0.1%".to_owned()
    } else if (99.95..100.0).contains(&percentage) {
        "over 99.9%".to_owned()
    } else {
        format!("{percentage:.1}%")
    }
}
