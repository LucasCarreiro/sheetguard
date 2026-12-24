use sheetguard::{Report, Rule, Subject};

pub fn summary(report: &Report) -> Vec<(String, Rule, Vec<u64>)> {
    report
        .findings
        .iter()
        .map(|finding| {
            let subject = match &finding.subject {
                Subject::Rows => "rows".to_owned(),
                Subject::Column { name, .. } => name.clone(),
                Subject::Columns(names) => names.join("+"),
            };
            let lines = finding.samples.iter().map(|sample| sample.line).collect();
            (subject, finding.rule, lines)
        })
        .collect()
}
