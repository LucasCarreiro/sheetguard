#![allow(dead_code)]

use std::path::{Path, PathBuf};

use sheetguard::{Report, Rule, Subject};

pub fn temporary(name: &str, content: &[u8]) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).unwrap();
    path
}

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
            let lines = finding
                .samples
                .iter()
                .map(|sample| sample.location.number)
                .collect();
            (subject, finding.rule, lines)
        })
        .collect()
}

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}
