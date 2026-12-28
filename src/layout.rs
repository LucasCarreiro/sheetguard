use std::collections::{HashMap, HashSet};

use crate::contract::{ColumnOrder, Contract, ExtraColumns, TypeName};
use crate::table::StoredType;

const OTHER_DELIMITERS: [char; 4] = [',', ';', '\t', '|'];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnProblem {
    Missing {
        name: String,
        lookalike: Option<Lookalike>,
    },
    Unexpected {
        name: String,
        position: usize,
    },
    Repeated {
        name: String,
        first: usize,
        position: usize,
    },
    Moved {
        name: String,
        position: usize,
        after: Option<String>,
    },
    OtherType {
        name: String,
        position: usize,
        found: StoredType,
        expected: TypeName,
    },
}

impl ColumnProblem {
    pub fn rule(&self) -> &'static str {
        match self {
            Self::Missing { .. } => "missing-column",
            Self::Unexpected { .. } => "unexpected-column",
            Self::Repeated { .. } => "repeated-column",
            Self::Moved { .. } => "moved-column",
            Self::OtherType { .. } => "stored-type",
        }
    }

    pub fn column(&self) -> &str {
        match self {
            Self::Missing { name, .. }
            | Self::Unexpected { name, .. }
            | Self::Repeated { name, .. }
            | Self::Moved { name, .. }
            | Self::OtherType { name, .. } => name,
        }
    }

    pub fn position(&self) -> Option<usize> {
        match self {
            Self::Missing { .. } => None,
            Self::Unexpected { position, .. }
            | Self::Repeated { position, .. }
            | Self::Moved { position, .. }
            | Self::OtherType { position, .. } => Some(*position),
        }
    }

    pub fn hides(&self, column: &str) -> bool {
        matches!(self, Self::Missing { name, .. } | Self::OtherType { name, .. } if name == column)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookalike {
    pub name: String,
    pub position: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub column: usize,
    pub field: usize,
}

#[derive(Debug)]
pub struct Layout {
    pub bindings: Vec<Binding>,
    pub problems: Vec<ColumnProblem>,
}

impl Layout {
    pub fn resolve(header: &[String], contract: &Contract) -> Self {
        let mut positions = HashMap::with_capacity(header.len());
        for (field, name) in header.iter().enumerate() {
            positions.entry(name.as_str()).or_insert(field);
        }
        let find = |name: &str| positions.get(name).copied();
        let declared: HashSet<&str> = contract
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect();
        let bindings: Vec<Binding> = contract
            .columns
            .iter()
            .enumerate()
            .filter_map(|(column, rules)| find(&rules.name).map(|field| Binding { column, field }))
            .collect();

        let mut strangers: Vec<usize> = Vec::new();
        let mut repeated = Vec::new();
        for (field, name) in header.iter().enumerate() {
            let is_declared = declared.contains(name.as_str());
            match find(name) {
                Some(first) if is_declared && first != field => {
                    repeated.push(ColumnProblem::Repeated {
                        name: name.clone(),
                        first: first + 1,
                        position: field + 1,
                    });
                }
                _ if !is_declared => strangers.push(field),
                _ => {}
            }
        }

        let mut problems = Vec::new();
        for column in &contract.columns {
            if find(&column.name).is_none() {
                let lookalike = strangers
                    .iter()
                    .position(|&field| look_alike(&column.name, &header[field]))
                    .map(|index| strangers.remove(index))
                    .map(|field| Lookalike {
                        name: header[field].clone(),
                        position: field + 1,
                    });
                problems.push(ColumnProblem::Missing {
                    name: column.name.clone(),
                    lookalike,
                });
            }
        }
        if contract.file.extra_columns == ExtraColumns::Reject {
            problems.extend(strangers.iter().map(|&field| ColumnProblem::Unexpected {
                name: header[field].clone(),
                position: field + 1,
            }));
        }
        problems.append(&mut repeated);
        if contract.file.column_order == ColumnOrder::Fixed {
            problems.extend(moved_columns(&bindings, contract));
        }
        Self { bindings, problems }
    }
}

fn moved_columns(bindings: &[Binding], contract: &Contract) -> Vec<ColumnProblem> {
    let fields: Vec<usize> = bindings.iter().map(|binding| binding.field).collect();
    let in_place = longest_increasing(&fields);
    let name = |binding: &Binding| contract.columns[binding.column].name.clone();
    bindings
        .iter()
        .enumerate()
        .filter(|(index, _)| !in_place.contains(index))
        .map(|(index, binding)| ColumnProblem::Moved {
            name: name(binding),
            position: binding.field + 1,
            after: index
                .checked_sub(1)
                .map(|previous| name(&bindings[previous])),
        })
        .collect()
}

fn longest_increasing(values: &[usize]) -> Vec<usize> {
    let mut lengths = vec![1usize; values.len()];
    let mut previous: Vec<Option<usize>> = vec![None; values.len()];
    for current in 0..values.len() {
        for candidate in 0..current {
            if values[candidate] < values[current] && lengths[candidate] + 1 > lengths[current] {
                lengths[current] = lengths[candidate] + 1;
                previous[current] = Some(candidate);
            }
        }
    }
    let mut next = (0..values.len()).max_by_key(|&index| lengths[index]);
    let mut chosen = Vec::new();
    while let Some(index) = next {
        chosen.push(index);
        next = previous[index];
    }
    chosen
}

pub fn likely_delimiter(header: &[String], contract: &Contract) -> Option<char> {
    let [line] = header else {
        return None;
    };
    OTHER_DELIMITERS.into_iter().find(|&delimiter| {
        line.contains(delimiter)
            && line
                .split(delimiter)
                .map(|name| name.trim_matches('"'))
                .any(|name| contract.columns.iter().any(|column| column.name == name))
    })
}

pub fn look_alike(left: &str, right: &str) -> bool {
    let (left, right) = (simplify(left), simplify(right));
    if left.is_empty() || right.is_empty() {
        return false;
    }
    let tolerance = left.len().min(right.len()) / 4;
    left.len().abs_diff(right.len()) <= tolerance && edit_distance(&left, &right) <= tolerance
}

fn simplify(name: &str) -> Vec<char> {
    name.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn edit_distance(left: &[char], right: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (index, from) in left.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (column, to) in right.iter().enumerate() {
            let substitution = diagonal + usize::from(from != to);
            diagonal = row[column + 1];
            row[column + 1] = substitution.min(diagonal + 1).min(row[column] + 1);
        }
    }
    row[right.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract(file: &str, names: &[&str]) -> Contract {
        let columns: String = names
            .iter()
            .map(|name| format!("[[column]]\nname = \"{name}\"\ntype = \"text\"\n"))
            .collect();
        Contract::parse(&format!("[file]\n{file}\n{columns}")).unwrap()
    }

    fn header(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn problems(file: &str, expected: &[&str], found: &[&str]) -> Vec<ColumnProblem> {
        Layout::resolve(&header(found), &contract(file, expected)).problems
    }

    #[test]
    fn accepts_the_declared_header() {
        assert_eq!(problems("", &["a", "b"], &["a", "b"]), []);
    }

    #[test]
    fn pairs_a_missing_column_with_the_one_that_replaced_it() {
        assert_eq!(
            problems(
                "",
                &["store", "unit_price", "sold_on"],
                &["store", "Unit Price", "channel"]
            ),
            [
                ColumnProblem::Missing {
                    name: "unit_price".into(),
                    lookalike: Some(Lookalike {
                        name: "Unit Price".into(),
                        position: 2
                    }),
                },
                ColumnProblem::Missing {
                    name: "sold_on".into(),
                    lookalike: None
                },
                ColumnProblem::Unexpected {
                    name: "channel".into(),
                    position: 3
                },
            ]
        );
    }

    #[test]
    fn blames_only_the_column_that_moved() {
        assert_eq!(
            problems("", &["a", "b", "c", "d", "e"], &["a", "c", "d", "e", "b"]),
            [ColumnProblem::Moved {
                name: "b".into(),
                position: 5,
                after: Some("a".into())
            }]
        );
        assert_eq!(
            problems("", &["a", "b", "c", "d"], &["b", "c", "d", "a"]),
            [ColumnProblem::Moved {
                name: "a".into(),
                position: 4,
                after: None
            }]
        );
    }

    #[test]
    fn keeps_an_extra_column_from_looking_like_a_reordering() {
        assert_eq!(
            problems("", &["a", "b", "c"], &["a", "new", "b", "c"]),
            [ColumnProblem::Unexpected {
                name: "new".into(),
                position: 2
            }]
        );
    }

    #[test]
    fn relaxes_order_and_extra_columns_on_request() {
        let file = "column_order = \"free\"\nextra_columns = \"allow\"";
        assert_eq!(problems(file, &["a", "b"], &["b", "x", "a"]), []);
    }

    #[test]
    fn binds_a_repeated_column_to_its_first_position() {
        let layout = Layout::resolve(&header(&["a", "b", "a"]), &contract("", &["a", "b"]));
        assert_eq!(
            layout.problems,
            [ColumnProblem::Repeated {
                name: "a".into(),
                first: 1,
                position: 3
            }]
        );
        assert_eq!(
            layout.bindings,
            [
                Binding {
                    column: 0,
                    field: 0
                },
                Binding {
                    column: 1,
                    field: 1
                }
            ]
        );
    }

    #[test]
    fn recognizes_a_header_split_by_another_delimiter() {
        let contract = contract("", &["sku", "price"]);
        assert_eq!(
            likely_delimiter(&header(&["sku;price"]), &contract),
            Some(';')
        );
        assert_eq!(
            likely_delimiter(&header(&["x\tprice"]), &contract),
            Some('\t')
        );
        assert_eq!(likely_delimiter(&header(&["other"]), &contract), None);
        assert_eq!(
            likely_delimiter(&header(&["sku;x", "price"]), &contract),
            None
        );
    }

    #[test]
    fn measures_similarity_without_matching_short_names() {
        assert!(look_alike("customer_id", "CustomerID"));
        assert!(look_alike("quantity", "quantitty"));
        assert!(!look_alike("sku", "sky"));
        assert!(!look_alike("price", "store"));
        assert!(!look_alike("a", ""));
    }
}
